use winfinite_theme::Environment;

/// What the user has chosen in the system settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preferences {
    pub environment: Environment,
    pub prefers_dark: bool,
    /// Days from Monday to the day that weeks start with.
    pub week_start: i8,
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            environment: Environment::default(),
            prefers_dark: true,
            week_start: 0,
        }
    }
}

pub fn read() -> Preferences {
    system::read()
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::Preferences;
    use windows::Win32::Foundation::TRUE;
    use windows::Win32::Graphics::Gdi::{
        COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
        SYS_COLOR_INDEX,
    };
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_ACTION,
        SystemParametersInfoW,
    };
    use windows::core::BOOL;
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    use winfinite_theme::{Color, Environment, HighContrast};

    const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    /// The first build where windows can ask for a backdrop.
    const BACKDROP_BUILD: u32 = 22621;

    pub fn read() -> Preferences {
        let translucent = personalize("EnableTransparency").unwrap_or(1) != 0;
        let has_backdrop = translucent && build().is_some_and(|build| build >= BACKDROP_BUILD);
        Preferences {
            environment: Environment {
                supports_acrylic: has_backdrop,
                supports_mica: has_backdrop,
                supports_transparency: translucent,
                high_contrast: high_contrast(),
                reduced_motion: !animations(),
                text_scale: text_scale(),
            },
            prefers_dark: personalize("AppsUseLightTheme") == Some(0),
            week_start: week_start().unwrap_or(0),
        }
    }

    fn week_start() -> Option<i8> {
        let region = CURRENT_USER.open(r"Control Panel\International").ok()?;
        let day = region.get_string("iFirstDayOfWeek").ok()?.parse().ok()?;
        (0..7).contains(&day).then_some(day)
    }

    fn personalize(value: &str) -> Option<u32> {
        CURRENT_USER.open(PERSONALIZE).ok()?.get_u32(value).ok()
    }

    fn build() -> Option<u32> {
        LOCAL_MACHINE
            .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
            .and_then(|key| key.get_string("CurrentBuildNumber"))
            .ok()?
            .parse()
            .ok()
    }

    fn text_scale() -> f32 {
        let percent = CURRENT_USER
            .open(r"Software\Microsoft\Accessibility")
            .and_then(|key| key.get_u32("TextScaleFactor"));
        percent.map_or(1.0, |percent| percent.clamp(100, 225) as f32 / 100.0)
    }

    fn animations() -> bool {
        let mut enabled = TRUE;
        ask(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&raw mut enabled).cast::<BOOL>(),
        );
        enabled.as_bool()
    }

    fn high_contrast() -> Option<HighContrast> {
        let mut info = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        ask(SPI_GETHIGHCONTRAST, info.cbSize, &raw mut info);
        info.dwFlags
            .contains(HCF_HIGHCONTRASTON)
            .then(|| HighContrast {
                background: system_color(COLOR_WINDOW),
                text: system_color(COLOR_WINDOWTEXT),
                muted: system_color(COLOR_GRAYTEXT),
                accent: system_color(COLOR_HIGHLIGHT),
            })
    }

    /// Leaves `answer` as it was when Windows doesn't know.
    fn ask<T>(question: SYSTEM_PARAMETERS_INFO_ACTION, size: u32, answer: *mut T) {
        // SAFETY: both callers pass the type that Windows documents for the question.
        unsafe { SystemParametersInfoW(question, size, Some(answer.cast()), Default::default()) }
            .ok();
    }

    fn system_color(index: SYS_COLOR_INDEX) -> Color {
        // SAFETY: takes no pointers.
        let [red, green, blue, _] = unsafe { GetSysColor(index) }.to_le_bytes();
        Color {
            red,
            green,
            blue,
            alpha: 255,
        }
    }
}

#[cfg(not(windows))]
mod system {
    pub fn read() -> super::Preferences {
        super::Preferences::default()
    }
}
