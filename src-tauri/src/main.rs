#![forbid(unsafe_code)]
// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // WDIO может продолжить запуск после ошибки onPrepare. До инициализации
    // WebKit проверяем и готовность профиля, и фактические пути процесса.
    #[cfg(feature = "e2e")]
    if !isolated_profile(|key| std::env::var_os(key).map(std::path::PathBuf::from)) {
        eprintln!("Не удалось подготовить изолированный профиль Aruna для E2E.");
        std::process::exit(1);
    }
    aruna_desktop_lib::run();
}

#[cfg(any(test, feature = "e2e"))]
fn isolated_profile(get: impl Fn(&str) -> Option<std::path::PathBuf>) -> bool {
    let Some(root) = get("ARUNA_E2E_SANDBOX") else {
        return false;
    };
    let home = root.join("home");
    root.is_absolute()
        && root
            .file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with("aruna-e2e-"))
        && get("HOME").as_ref() == Some(&home)
        && get("CFFIXED_USER_HOME").as_ref() == Some(&home)
        && get("TMPDIR") == Some(root.join("tmp"))
}

#[test]
fn e2e_requires_a_ready_profile_and_all_three_redirects() {
    let env = [
        ("ARUNA_E2E_SANDBOX", "/tmp/aruna-e2e-test"),
        ("HOME", "/tmp/aruna-e2e-test/home"),
        ("CFFIXED_USER_HOME", "/tmp/aruna-e2e-test/home"),
        ("TMPDIR", "/tmp/aruna-e2e-test/tmp/"),
    ];
    let get = |key: &str| {
        env.iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| (*v).into())
    };
    assert!(isolated_profile(get));
    for (bad, _) in env {
        assert!(!isolated_profile(|k| if k == bad { None } else { get(k) }));
        assert!(!isolated_profile(|k| if k == bad {
            Some("/Users/reader".into())
        } else {
            get(k)
        }));
    }
}
