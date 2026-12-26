use proptest::prelude::*;
use std::fs;
use winfinite_theme::{
    Color, Environment, HighContrast, Library, LibraryError, Palette, Surface, Theme, ThemeError,
    resolve,
};

fn library() -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::new(dir.path().join("themes"));
    (dir, library)
}

fn grounds(palette: &Palette, surface: Surface) -> [Color; 2] {
    let below = match (surface, palette.is_dark) {
        (Surface::Transparent, _) => [Color::BLACK, Color::WHITE],
        (_, true) => [Color::BLACK, Color::gray(0x70)],
        (_, false) => [Color::gray(0x90), Color::WHITE],
    };
    below.map(|below| palette.background.over(below))
}

fn assert_readable(palette: &Palette, surface: Surface) {
    for ground in grounds(palette, surface) {
        let selected = palette.selection.over(ground);
        for (what, color, on, least) in [
            ("text", palette.text, ground, 4.5),
            ("muted", palette.muted, ground, 4.5),
            ("error", palette.error, ground, 4.5),
            ("accent", palette.accent, ground, 3.0),
            ("selected text", palette.text, selected, 4.5),
            ("selected detail", palette.muted, selected, 4.5),
            ("chip", palette.text, palette.chip.over(ground), 4.5),
        ] {
            let contrast = color.contrast(on);
            assert!(contrast >= least - 0.01, "{what}: {contrast} on {on}");
        }
    }
}

#[test]
fn built_in_themes_are_readable_and_keep_their_opacity() {
    let (_dir, library) = library();
    let themes = library.list();
    assert_eq!(themes.len(), 5);
    let mut surfaces = Vec::new();
    for info in themes {
        let theme = library.load(&info.id).unwrap();
        let resolved = resolve(&theme, &Environment::default());
        assert_readable(&resolved.palette, theme.surface);
        let change = (resolved.theme.opacity - theme.opacity).abs();
        assert!(change < 0.01, "{} is too transparent", info.name);
        assert_eq!(resolved.palette.text, theme.colors.text, "{}", info.name);
        surfaces.push(theme.surface);
    }
    for surface in Surface::ALL {
        assert!(surfaces.contains(&surface), "{surface:?} has no theme");
    }
}

#[test]
fn a_theme_overrides_only_what_it_mentions() {
    let base = Theme::parse("base = \"midnight\"").unwrap();
    let theme = Theme::parse(
        "base = \"midnight\"\nname = \"Mine\"\n[colors]\naccent = \"#ff0000\"\n[shape]\nradius = 2",
    )
    .unwrap();
    assert_eq!(theme.colors.accent.to_string(), "#ff0000");
    assert_eq!(theme.colors.text, base.colors.text);
    assert_eq!((theme.shape.radius, theme.shape.border), (2.0, 1.0));
    assert_eq!(Theme::parse(&theme.to_toml().unwrap()), Ok(theme));
}

#[test]
fn mistakes_are_explained() {
    let message = |text: &str| Theme::parse(text).unwrap_err().to_string();
    let bad_color = message("base = \"midnight\"\n[colors]\ntext = \"red\"");
    assert!(
        bad_color.contains("line 3") && bad_color.contains("#1a2b3c"),
        "{bad_color}"
    );
    assert!(message("base = \"midnight\"\nradious = 3").contains("radious"));
    assert!(message("name = \"Incomplete\"").contains("missing field"));
    assert_eq!(
        Theme::parse("base = \"nope\""),
        Err(ThemeError::UnknownBase("nope".to_owned()))
    );
    assert_eq!(
        message("base = \"midnight\"\n[layout]\nwidth = 99999"),
        "layout.width has to be between 360 and 1600"
    );
    assert!(Theme::parse("base = \"midnight\"\nopacity = nan").is_err());
    assert_eq!(Theme::parse(&"#".repeat(70_000)), Err(ThemeError::TooLarge));
}

#[test]
fn a_broken_file_falls_back_to_the_default() {
    let (_dir, library) = library();
    fs::create_dir_all(library.folder()).unwrap();
    fs::write(library.path("mine"), "not a theme").unwrap();
    let (theme, error) = library.load_or_default("mine");
    assert_eq!(theme, library.load(Library::DEFAULT).unwrap());
    assert!(matches!(error, Some(LibraryError::Theme(_))));
    let (_, error) = library.load_or_default("missing");
    assert!(matches!(error, Some(LibraryError::Unknown(_))));
}

#[test]
fn import_and_export_round_trip() {
    let (dir, library) = library();
    let file = dir.path().join("Slate.toml");
    library.export("slate", &file).unwrap();
    assert!(!fs::read_to_string(&file).unwrap().contains("base"));
    let id = library.import(&file).unwrap();
    assert_eq!(id, "slate-2");
    assert_eq!(library.load(&id).unwrap(), library.load("slate").unwrap());
    assert_eq!(library.list().len(), 6);
    fs::write(&file, "broken").unwrap();
    assert!(library.import(&file).is_err());
    assert_eq!(library.list().len(), 6);
}

#[test]
fn ids_stay_inside_the_library() {
    let (_dir, library) = library();
    for id in [
        "../../evil",
        "C:\\evil",
        "/etc/evil",
        "..",
        "",
        "nul",
        "com1",
    ] {
        let path = library.path(id);
        assert_eq!(path.parent(), Some(library.folder()), "{id}");
        assert!(!["nul", "com1", ".."].contains(&path.file_stem().unwrap().to_str().unwrap()));
    }
}

#[test]
fn preferences_of_the_machine_win() {
    let (_dir, library) = library();
    let theme = library.load("midnight").unwrap();
    let plain = resolve(
        &theme,
        &Environment {
            supports_acrylic: false,
            reduced_motion: true,
            text_scale: 1.5,
            ..Environment::default()
        },
    );
    assert_eq!(plain.theme.surface, Surface::Flat);
    assert_eq!(plain.palette.background.opacity(), 1.0);
    assert_eq!(plain.theme.motion.milliseconds, 0);
    assert_eq!(plain.theme.text.name, theme.text.name * 1.5);

    let chosen = HighContrast {
        background: Color::BLACK,
        text: Color::WHITE,
        muted: Color::gray(200),
        accent: Color::gray(250),
    };
    let contrast = resolve(
        &theme,
        &Environment {
            high_contrast: Some(chosen),
            ..Environment::default()
        },
    );
    assert_eq!(contrast.palette.background, Color::BLACK);
    assert_eq!(contrast.palette.text, Color::WHITE);
    assert_eq!(contrast.theme.surface, Surface::Flat);
}

fn color() -> impl Strategy<Value = Color> {
    any::<[u8; 4]>().prop_map(|[red, green, blue, alpha]| Color {
        red,
        green,
        blue,
        alpha,
    })
}

proptest! {
    #[test]
    fn any_theme_becomes_readable(
        colors in proptest::array::uniform8(color()),
        surface in proptest::sample::select(&Surface::ALL[..]),
        opacity in 0.0f32..=1.0,
    ) {
        let mut theme = Theme::parse("base = \"midnight\"").unwrap();
        let [background, text, muted, accent, selection, border, chip, error] = colors;
        theme.surface = surface;
        theme.opacity = opacity;
        theme.colors.background = background;
        theme.colors.text = text;
        theme.colors.muted = muted;
        theme.colors.accent = accent;
        theme.colors.selection = selection;
        theme.colors.border = border;
        theme.colors.chip = chip;
        theme.colors.error = error;
        let resolved = resolve(&theme, &Environment::default());
        assert_readable(&resolved.palette, surface);
    }

    #[test]
    fn colors_round_trip(color in color()) {
        prop_assert_eq!(color.to_string().parse::<Color>(), Ok(color));
    }

    #[test]
    fn arbitrary_text_never_panics(text in "\\PC{0,200}") {
        let _ = Theme::parse(&text);
    }
}

#[test]
fn numbers_and_colours_can_be_edited_by_name() {
    use winfinite_theme::{COLOR_SLOTS, NUMBERS};
    let mut theme = Theme::default();
    for number in &NUMBERS {
        assert!((number.min..=number.max).contains(&(number.get)(&theme)));
        (number.set)(&mut theme, number.max);
        assert_eq!((number.get)(&theme), number.max, "{}", number.name);
        assert!(theme.clone().checked().is_ok());
        (number.set)(&mut theme, number.max + 1.0);
        assert!(theme.clone().checked().is_err(), "{}", number.name);
        (number.set)(&mut theme, number.min);
    }
    let red = "#ff0000".parse().unwrap();
    for slot in &COLOR_SLOTS {
        (slot.set)(&mut theme.colors, red);
        assert_eq!((slot.get)(&theme.colors), red);
    }
}
