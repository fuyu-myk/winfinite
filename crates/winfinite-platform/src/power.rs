#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub is_charging: bool,
}

/// Nothing on computers without a battery.
pub fn battery() -> Option<Battery> {
    system::battery()
}

#[cfg_attr(not(windows), allow(dead_code))]
fn parse(flag: u8, percent: u8, line: u8) -> Option<Battery> {
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    const PLUGGED_IN: u8 = 1;
    let is_known = flag != UNKNOWN && flag & NO_BATTERY == 0 && percent <= 100;
    is_known.then_some(Battery {
        percent,
        is_charging: line == PLUGGED_IN,
    })
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{Battery, parse};
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    pub fn battery() -> Option<Battery> {
        let mut status = SYSTEM_POWER_STATUS::default();
        // SAFETY: the output is writable.
        unsafe { GetSystemPowerStatus(&raw mut status) }.ok()?;
        parse(
            status.BatteryFlag,
            status.BatteryLifePercent,
            status.ACLineStatus,
        )
    }
}

#[cfg(not(windows))]
mod system {
    pub fn battery() -> Option<super::Battery> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_batteries_count() {
        let battery = |percent, is_charging| {
            Some(Battery {
                percent,
                is_charging,
            })
        };
        assert_eq!(parse(1, 82, 0), battery(82, false));
        assert_eq!(parse(8, 100, 1), battery(100, true));
        assert_eq!(parse(128, 255, 1), None);
        assert_eq!(parse(255, 50, 1), None);
        assert_eq!(parse(0, 255, 0), None);
    }
}
