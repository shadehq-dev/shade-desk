use desk_core::home::Home;
use std::ffi::OsString;
use std::path::PathBuf;

fn vars(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
    move |name| {
        pairs
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| OsString::from(value))
    }
}

#[test]
fn shade_desk_home_wins() {
    let home = Home::resolve(vars(&[
        ("SHADE_DESK_HOME", "/data/desk"),
        ("LOCALAPPDATA", "C:/x"),
        ("HOME", "/h"),
    ]))
    .unwrap();
    assert_eq!(home.root(), PathBuf::from("/data/desk"));
    assert_eq!(home.logs_dir("blog"), PathBuf::from("/data/desk/logs/blog"));
}

#[test]
fn falls_back_to_the_systems_data_folder() {
    let home = Home::resolve(vars(&[("LOCALAPPDATA", "C:/Users/u/AppData/Local"), ("HOME", "/h")])).unwrap();
    let expected = if cfg!(windows) {
        "C:/Users/u/AppData/Local/shade-desk"
    } else {
        "/h/.local/share/shade-desk"
    };
    assert_eq!(home.root(), PathBuf::from(expected));
    assert!(Home::resolve(vars(&[])).is_err());
}
