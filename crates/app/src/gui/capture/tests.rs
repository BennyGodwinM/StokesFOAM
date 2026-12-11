//! Tests of the screenshot mode's own parts.
use super::*;
use std::collections::HashSet;

fn gradient(width: usize, height: usize) -> Picture {
    let mut rgb = Vec::new();
    for y in 0..height {
        for x in 0..width {
            rgb.extend_from_slice(&[x as u8, y as u8, (x + y) as u8]);
        }
    }
    Picture { width, height, rgb }
}

#[test]
fn test_parse_theme_accepts_dark_and_light_and_names_the_fix_otherwise() {
    assert_eq!(parse_theme("dark"), Ok(ThemeChoice::Dark));
    assert_eq!(parse_theme("light"), Ok(ThemeChoice::Light));
    let error = parse_theme("sepia").unwrap_err();
    assert!(error.contains("'sepia'"), "{error}");
    assert!(error.contains("--capture-theme dark"), "{error}");
}

#[test]
fn test_picture_path_puts_the_print_set_in_its_own_folder() {
    let dir = Path::new("shots");
    assert_eq!(
        picture_path(dir, "about", ThemeChoice::Dark, 1),
        Path::new("shots").join("about-dark.png")
    );
    assert_eq!(
        picture_path(dir, "about", ThemeChoice::Light, 2),
        Path::new("shots").join("2x").join("about-light.png")
    );
}

#[test]
fn test_crop_takes_the_rectangle_in_points_at_the_scale() {
    let picture = gradient(40, 30);
    let one = picture.crop([10.0, 5.0, 8.0, 4.0], 1).unwrap();
    assert_eq!((one.width, one.height), (8, 4));
    // Its first pixel is the source's (10, 5).
    assert_eq!(&one.rgb[0..3], &[10, 5, 15]);

    let two = picture.crop([5.0, 2.0, 4.0, 3.0], 2).unwrap();
    assert_eq!((two.width, two.height), (8, 6));
    assert_eq!(&two.rgb[0..3], &[10, 4, 14]);
}

#[test]
fn test_crop_is_clamped_to_the_picture_and_empty_outside_it() {
    let picture = gradient(20, 20);
    let clamped = picture.crop([15.0, 15.0, 100.0, 100.0], 1).unwrap();
    assert_eq!((clamped.width, clamped.height), (5, 5));
    assert!(picture.crop([30.0, 0.0, 5.0, 5.0], 1).is_none());
    assert!(picture.crop([0.0, 0.0, 0.0, 5.0], 1).is_none());
}

#[test]
fn test_is_blank_only_for_a_single_colour() {
    let blank = Picture {
        width: 2,
        height: 2,
        rgb: vec![7; 12],
    };
    assert!(blank.is_blank());
    assert!(!gradient(4, 4).is_blank());
}

#[test]
fn test_write_png_round_trips_the_pixels() {
    let dir = std::env::temp_dir().join(format!("sf-capture-png-{}", std::process::id()));
    let path = dir.join("nested").join("a.png");
    let picture = gradient(13, 7);
    picture.write_png(&path).unwrap();

    let decoder = png::Decoder::new(std::fs::File::open(&path).unwrap());
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).unwrap();
    assert_eq!((info.width, info.height), (13, 7));
    assert_eq!(info.color_type, png::ColorType::Rgb);
    assert_eq!(&buffer[..info.buffer_size()], picture.rgb.as_slice());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_every_screen_of_the_guide_has_exactly_one_shot() {
    let names = shot_names();
    let unique: HashSet<_> = names.iter().collect();
    assert_eq!(unique.len(), names.len(), "duplicate shot names: {names:?}");
    for expected in [
        "main-window",
        "first-run-check",
        "about",
        "settings-openfoam",
        "s01-geometry-empty",
        "s01-geometry-loading",
        "s01-geometry-populated",
        "s01-geometry-error",
        "s02-mesh-empty",
        "s02-mesh-loading",
        "s02-mesh-populated",
        "s02-mesh-error",
        "s02-mesh-gate-failed",
        "s03-case-setup-step1",
        "s03-case-setup-step2",
        "s03-case-setup-step3",
        "s03-case-setup-step4",
        "s04-run-idle",
        "s04-run-running",
        "s04-run-converged",
        "s04-run-failed",
        "s05-post-empty",
        "s05-post-populated",
        "s06-history-empty",
        "s06-history-populated",
        "s06-history-rollback-dialog",
        "s06-history-dependency-dialog",
        "s02-mesh-quality-checks",
        "s05-post-field",
        "command-palette",
        "detached-window",
        "workspace-layouts",
        "viewer-menus",
        "viewer-menu-colour",
        "viewer-menu-select",
        "viewer-image-export",
        "help-panel",
        "paraview-settings",
        "paraview-split-button",
        "paraview-catalyst",
    ] {
        assert!(names.contains(&expected), "no shot named {expected}");
    }
}

#[test]
fn test_the_close_ups_are_named_for_their_screen_and_fit_the_window() {
    let mut seen = HashSet::new();
    for shot in shots::ALL {
        for crop in shot.crops {
            assert!(seen.insert(crop.name), "duplicate close-up {}", crop.name);
            assert!(
                crop.name.contains("-crop-"),
                "{} is not named <screen>-crop-<name>",
                crop.name
            );
            let [x, y, w, h] = crop.rect;
            assert!(w > 0.0 && h > 0.0, "{} is empty", crop.name);
            assert!(
                x >= 0.0 && y >= 0.0 && x + w <= WINDOW_POINTS.0 && y + h <= WINDOW_POINTS.1,
                "{} sticks out of the {}x{} window",
                crop.name,
                WINDOW_POINTS.0,
                WINDOW_POINTS.1
            );
        }
    }
    assert!(seen.len() >= 6, "the guide wants at least six close-ups");
}

#[test]
fn test_capture_screens_refuses_a_bad_theme_scale_or_shot_name() {
    let dir = std::env::temp_dir().join("sf-capture-never-written");
    let invalid = crate::cli::EXIT_INVALID_INVOCATION;
    assert_eq!(capture_screens(&dir, "sepia", 1, &[], None), invalid);
    assert_eq!(capture_screens(&dir, "dark", 3, &[], None), invalid);
    assert_eq!(
        capture_screens(&dir, "dark", 1, &["no-such-shot".to_string()], None),
        invalid
    );
    assert!(!dir.exists());
}

/// The layout-floor check runs the shots at another window size; it may not go below the app's
/// 1024 x 768 minimum window.
#[test]
fn test_the_capture_window_size_parses_and_refuses_below_the_minimum() {
    assert_eq!(parse_window("1024x768"), Ok((1024.0, 768.0)));
    assert_eq!(parse_window("1920X1080"), Ok((1920.0, 1080.0)));
    for bad in ["1023x768", "1024x767", "800x600", "1024", "axb", ""] {
        assert!(parse_window(bad).is_err(), "{bad}");
    }
    use clap::Parser;
    let cli = crate::cli::Cli::try_parse_from([
        "stokesfoam",
        "--capture-screens",
        "out",
        "--capture-window",
        "1024x768",
    ])
    .unwrap();
    assert_eq!(cli.capture_window.as_deref(), Some("1024x768"));
    assert!(
        crate::cli::Cli::try_parse_from(["stokesfoam", "--capture-window", "1024x768"]).is_err()
    );
}

#[test]
fn test_the_hidden_flags_parse_and_default_to_dark_at_scale_one() {
    use clap::Parser;
    let cli = crate::cli::Cli::try_parse_from(["stokesfoam", "--capture-screens", "out"]).unwrap();
    assert_eq!(cli.capture_screens, Some(PathBuf::from("out")));
    assert_eq!(cli.capture_theme, "dark");
    assert_eq!(cli.capture_scale, 1);
    assert!(cli.capture_only.is_empty());

    let cli = crate::cli::Cli::try_parse_from([
        "stokesfoam",
        "--capture-screens",
        "out",
        "--capture-theme",
        "light",
        "--capture-scale",
        "2",
        "--capture-only",
        "about,main-window",
    ])
    .unwrap();
    assert_eq!(cli.capture_theme, "light");
    assert_eq!(cli.capture_scale, 2);
    assert_eq!(cli.capture_only, ["about", "main-window"]);

    // The options mean nothing without the mode.
    assert!(crate::cli::Cli::try_parse_from(["stokesfoam", "--capture-theme", "light"]).is_err());
}

#[test]
fn test_a_shot_that_needs_no_project_runs_without_a_window() {
    let shot = shots::ALL
        .iter()
        .find(|s| s.name == "first-run-check")
        .unwrap();
    let mut app = shots::fresh_app(ThemeChoice::Light);
    let shadow = egui::Context::default();
    let root = std::env::temp_dir();
    let mut stage = Stage {
        app: &mut app,
        shadow: &shadow,
        root: &root,
        theme: ThemeChoice::Light,
        share_ui: false,
    };
    assert!(matches!((shot.setup)(&mut stage), Ok(Outcome::Ready)));
}
