mod fixtures;

use desk_core::home::Home;
use desk_core::postgres::Postgres;
use desk_core::registry::{Registry, Service};
use desk_core::site::{
    Ports, Status, Stored, Values, admin_password, dash_url, env_path, files_url, frontend_url, mail_url,
    owner_code_in, status_problems, token_from, write_env_block,
};
use desk_core::valkey::Valkey;
use fixtures::TempDir;
use std::path::Path;

/// A workspace with the packages' manifests the specs read, registered in a Desk home of its own.
fn workspace_site(dir: &Path) -> (Home, desk_core::registry::Site) {
    let folder = dir.join("shade-workspace");
    fixtures::workspace(&folder, &["website"]);
    fixtures::write(
        &folder,
        "shade/apps/dash/node_modules/nuxt/package.json",
        r#"{"bin":{"nuxt":"bin/nuxt.mjs"}}"#,
    );
    fixtures::write(
        &folder,
        "site/node_modules/astro/package.json",
        r#"{"bin":{"astro":"./bin/astro.mjs"}}"#,
    );
    let mut registry = Registry::default();
    let mut site = registry.add(&folder, Some("ws")).unwrap().clone();
    // These specs are the dev mode's (the watcher, the dash's dev server); the production profile runs the image.
    site.mode = desk_core::registry::Mode::Dev;
    site.release = false;
    (Home::at(dir.join("home")), site)
}

fn env<'a>(spec: &'a desk_core::process::Spec, name: &str) -> &'a str {
    spec.env
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
        .unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn addresses_and_ports() {
    assert_eq!(dash_url("blog"), "http://dash.blog.localhost:4780");
    assert_eq!(frontend_url("blog"), "http://blog.localhost:4780");
    assert_eq!(mail_url("blog"), "http://mail.blog.localhost:4780");
    assert_eq!(files_url("blog"), "http://files.blog.localhost:4780");
}

#[test]
fn services_switched_on_add_their_environment_and_keep_their_secrets() {
    let dir = TempDir::new();
    let (home, mut site) = workspace_site(dir.path());
    let postgres = Postgres::with("bin".into(), home.postgres_dir(), 5480);
    let valkey = Valkey::with("v", 5481, home.root().join("valkey"));
    let api = |site: &desk_core::registry::Site| {
        Values::new(
            &home,
            site,
            &postgres,
            &valkey,
            &mut Stored::load(&home, &site.name).unwrap(),
        )
        .unwrap()
        .api()
    };
    let has = |spec: &desk_core::process::Spec, name: &str| spec.env.iter().any(|(key, _)| key == name);

    // None on: uploads in the site's folder, nothing else.
    let none = api(&site);
    assert_eq!(env(&none, "STORAGE_DRIVER"), "local");
    for name in ["SHADE_SMTP_ALLOW_INTERNAL", "SHADE_PROGRAMS_URL", "STORAGE_S3_BUCKET"] {
        assert!(!has(&none, name), "{name}");
    }

    site.services = Service::ALL.to_vec();
    let all = api(&site);
    assert_eq!(env(&all, "SHADE_SMTP_ALLOW_INTERNAL"), "true");
    assert_eq!(env(&all, "STORAGE_DRIVER"), "s3");
    // Once: s3 replaces the local driver rather than following it.
    assert_eq!(all.env.iter().filter(|(key, _)| key == "STORAGE_DRIVER").count(), 1);
    assert!(!has(&all, "STORAGE_LOCAL_ROOT"));
    assert_eq!(env(&all, "STORAGE_S3_ENDPOINT"), "http://127.0.0.1:5505");
    assert_eq!(env(&all, "STORAGE_S3_FORCE_PATH_STYLE"), "true");
    assert_eq!(
        env(&all, "STORAGE_PUBLIC_BASE_URL"),
        "http://files.ws.localhost:4780/uploads"
    );
    assert_eq!(env(&all, "SHADE_PROGRAMS_URL"), "http://127.0.0.1:5507");
    // shade-programs wants a token of at least 32 characters.
    assert!(env(&all, "SHADE_PROGRAMS_TOKEN").len() >= 32);

    // The secrets are made once and kept.
    let again = api(&site);
    for name in [
        "STORAGE_S3_ACCESS_KEY_ID",
        "STORAGE_S3_SECRET_ACCESS_KEY",
        "SHADE_PROGRAMS_TOKEN",
    ] {
        assert_eq!(env(&again, name), env(&all, name), "{name}");
    }
    // The dash's dev server gets them as the API does; the frontend never.
    let values = Values::new(
        &home,
        &site,
        &postgres,
        &valkey,
        &mut Stored::load(&home, "ws").unwrap(),
    )
    .unwrap();
    assert_eq!(env(&values.dash().unwrap(), "STORAGE_DRIVER"), "s3");
    let frontend = values.frontend(&Stored::load(&home, "ws").unwrap()).unwrap().unwrap();
    for name in ["STORAGE_S3_SECRET_ACCESS_KEY", "SHADE_PROGRAMS_TOKEN"] {
        assert!(!has(&frontend, name), "{name}");
    }
}

#[test]
fn every_process_gets_the_sites_own_values() {
    let dir = TempDir::new();
    let (home, site) = workspace_site(dir.path());
    let postgres = Postgres::with("bin".into(), home.postgres_dir(), 5480);
    let valkey = Valkey::with("v", 5481, home.root().join("valkey"));
    let mut stored = Stored::load(&home, &site.name).unwrap();
    let values = Values::new(&home, &site, &postgres, &valkey, &mut stored).unwrap();
    assert_eq!(
        values.ports,
        Ports {
            api: 5500,
            dash: 5501,
            frontend: 5502,
            mail_smtp: 5503,
            mail_inbox: 5504,
            files: 5505,
            files_console: 5506,
            services: 5507,
        }
    );

    // Secrets are made once and kept.
    let again = Values::new(
        &home,
        &site,
        &postgres,
        &valkey,
        &mut Stored::load(&home, &site.name).unwrap(),
    )
    .unwrap();
    assert_eq!(
        (&again.database_url, &again.app_secret),
        (&values.database_url, &values.app_secret)
    );
    // SHADE runs as the role that owns nothing; the owner migrates, the backup role reads for backups.
    for (url, role) in [
        (&values.database_url, "deskapp_ws"),
        (&values.database_owner_url, "desk_ws"),
        (&values.database_backup_url, "deskbackup_ws"),
    ] {
        assert!(
            url.starts_with(&format!("postgres://{role}:")) && url.ends_with("@127.0.0.1:5480/desk_ws"),
            "{role}"
        );
    }
    let passwords = Stored::load(&home, &site.name).unwrap().role_passwords().unwrap();
    assert!(passwords.owner != passwords.app && passwords.app != passwords.backup);
    assert_eq!(again.database_owner_url, values.database_owner_url);
    assert_eq!(again.database_backup_url, values.database_backup_url);
    assert!(values.redis_url.ends_with("@127.0.0.1:5481/0"));

    let api = values.api();
    // Desk's watcher, the entry, then the sources it watches (`watch_paths`).
    assert_eq!(api.args[..3], ["-e", desk_core::site::API_WATCH, "src/server.ts"]);
    assert_eq!(api.args[3..].len(), values.watch_paths().len());
    assert_eq!(api.cwd, site.folder.join("shade/apps/api"));
    assert_eq!(env(&api, "PORT"), "5500");
    assert_eq!(env(&api, "SHADE_API_URL"), "http://dash.ws.localhost:4780");
    // The account links and the sign-in cookie land on the site's own dash address.
    assert_eq!(env(&api, "SHADE_ACCOUNT_URL"), "http://dash.ws.localhost:4780");
    assert_eq!(env(&api, "SHADE_DEV_MODULES"), "../modules/website");
    assert_eq!(env(&api, "MIGRATE_ON_START"), "true");
    assert_eq!(env(&api, "DATABASE_URL"), values.database_url);
    assert_eq!(env(&api, "DATABASE_OWNER_URL"), values.database_owner_url);
    assert_eq!(env(&api, "DATABASE_BACKUP_URL"), values.database_backup_url);
    assert!(env(&api, "STORAGE_LOCAL_ROOT").contains("ws"));
    assert_eq!(api.log, home.logs_dir("ws").join("api.log"));

    let dash = values.dash().unwrap();
    assert!(dash.args[0].to_string_lossy().ends_with("bin/nuxt.mjs"));
    assert_eq!((env(&dash, "NUXT_PORT"), env(&dash, "PORT")), ("5501", "5501"));
    assert_eq!(env(&dash, "SHADE_API_DEV_URL"), "http://localhost:5500");
    // The dash's dev server gets the running role's address only.
    assert_eq!(env(&dash, "DATABASE_URL"), values.database_url);
    for owner_or_backup in ["DATABASE_OWNER_URL", "DATABASE_BACKUP_URL"] {
        assert!(
            dash.env.iter().all(|(key, _)| key != owner_or_backup),
            "{owner_or_backup}"
        );
    }

    let frontend = values.frontend(&stored).unwrap().unwrap();
    assert!(frontend.args.iter().any(|arg| arg == "5502"));
    assert_eq!(env(&frontend, "SHADE_API_URL"), "http://localhost:5500");
    assert_eq!(env(&frontend, "SHADE_USER_URL"), "http://dash.ws.localhost:4780");
    // The frontend never gets SHADE's secrets: its build runs modules' site code.
    for secret in [
        "DATABASE_URL",
        "DATABASE_OWNER_URL",
        "DATABASE_BACKUP_URL",
        "APP_SECRET",
        "REDIS_URL",
    ] {
        assert!(frontend.env.iter().all(|(key, _)| key != secret), "{secret}");
    }
}

#[test]
fn the_image_containers_environment_uses_the_hosts_address_and_the_images_data_paths() {
    let dir = TempDir::new();
    let (home, mut site) = workspace_site(dir.path());
    let postgres = Postgres::with("bin".into(), home.postgres_dir(), 5480);
    let valkey = Valkey::with("v", 5481, home.root().join("valkey"));
    let mut stored = Stored::load(&home, &site.name).unwrap();
    site.mode = desk_core::registry::Mode::Image;
    let values = Values::new(&home, &site, &postgres, &valkey, &mut stored).unwrap();
    let env = values.container_env();
    let get = |name: &str| env.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
    // Desk's Postgres and Valkey are the host's from inside a container.
    assert!(
        get("DATABASE_URL").unwrap().contains("host.docker.internal:5480"),
        "{:?}",
        get("DATABASE_URL")
    );
    assert!(
        get("REDIS_URL").unwrap().contains("host.docker.internal:5481"),
        "{:?}",
        get("REDIS_URL")
    );
    // The image's own data paths, mounted from the site's folder.
    assert_eq!(get("MODULE_PACKAGES_DIR"), Some("/app/data/module-packages"));
    assert_eq!(get("STORAGE_LOCAL_ROOT"), Some("/app/data/uploads"));
    // Dev modules are refused in an image; the container gets none.
    assert_eq!(get("SHADE_DEV_MODULES"), Some(""));
    // The container listens on its published port on all interfaces.
    assert_eq!((get("PORT"), get("HOST")), (Some("5500"), Some("0.0.0.0")));
    // The addresses the team and visitors use stay the proxy's.
    assert_eq!(get("SHADE_API_URL"), Some("http://dash.ws.localhost:4780"));
    assert_eq!(get("SHADE_ACCOUNT_URL"), Some("http://dash.ws.localhost:4780"));
}

#[test]
fn the_containers_environment_also_carries_the_sites_own_env_file() {
    let dir = TempDir::new();
    let (home, site) = workspace_site(dir.path());
    let postgres = Postgres::with("bin".into(), home.postgres_dir(), 5480);
    let valkey = Valkey::with("v", 5481, home.root().join("valkey"));
    let mut stored = Stored::load(&home, &site.name).unwrap();
    let values = Values::new(&home, &site, &postgres, &valkey, &mut stored).unwrap();
    let get =
        |env: &[(String, String)], name: &str| env.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone());
    // Without a .env, the container gets Desk's values only.
    let env = values.container_env();
    assert_eq!(get(&env, "SHADE_TRUSTED_MODULE_KEYS").as_deref(), None);

    // With one, its variables go to the container too (a production instance needs them, e.g.
    // SHADE_TRUSTED_MODULE_KEYS), and Desk's own value wins where both set a name.
    fixtures::write(
        &site.folder,
        "shade/.env",
        "SHADE_TRUSTED_MODULE_KEYS=key-1,key-2\nSHADE_LOG_FORMAT=json\n",
    );
    let env = values.container_env();
    assert_eq!(get(&env, "SHADE_TRUSTED_MODULE_KEYS").as_deref(), Some("key-1,key-2"));
    // Desk sets SHADE_LOG_FORMAT itself; its value wins over the file's, as process environment wins over .env.
    assert_eq!(get(&env, "SHADE_LOG_FORMAT").as_deref(), Some("text"));
}

#[test]
fn release_mode_writes_the_marker_into_apps_api_and_disables_the_dashs_devtools() {
    let dir = TempDir::new();
    let (home, mut site) = workspace_site(dir.path());
    let postgres = Postgres::with("bin".into(), home.postgres_dir(), 5480);
    let valkey = Valkey::with("v", 5481, home.root().join("valkey"));
    let marker = site.folder.join("shade/apps/api/release-build.json");

    // Off: no marker, and the dash starts with DevTools as the checkout's config wants.
    desk_core::site::set_release_marker(&site, false).unwrap();
    assert!(!marker.exists());
    let mut stored = Stored::load(&home, &site.name).unwrap();
    let values = Values::new(&home, &site, &postgres, &valkey, &mut stored).unwrap();
    let dash = values.dash().unwrap();
    assert!(dash.env.iter().all(|(key, _)| key != "NUXT_DEVTOOLS"));

    // On: the marker the SHADE image carries, and the dash starts with DevTools disabled.
    site.release = true;
    desk_core::site::set_release_marker(&site, true).unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "{\"release\":true}\n");
    let values = Values::new(&home, &site, &postgres, &valkey, &mut stored).unwrap();
    assert_eq!(env(&values.dash().unwrap(), "NUXT_DEVTOOLS"), "false");

    // Off again: the marker goes.
    desk_core::site::set_release_marker(&site, false).unwrap();
    assert!(!marker.exists());
}

#[test]
fn the_admin_password_lives_in_the_sites_env_block() {
    let dir = TempDir::new();
    let (_, site) = workspace_site(dir.path());
    assert!(admin_password(&site).is_err());

    std::fs::write(
        env_path(&site),
        "# Admin: from pnpm dev\nDATABASE_URL=postgres://shade:shade@localhost:5432/shade\n",
    )
    .unwrap();
    write_env_block(&site, "first").unwrap();
    write_env_block(&site, "second").unwrap();
    assert_eq!(admin_password(&site).unwrap(), "second");
    let text = std::fs::read_to_string(env_path(&site)).unwrap();
    assert!(text.starts_with("# Admin: from pnpm dev\nDATABASE_URL=postgres://shade:shade@localhost:5432/shade\n"));
    assert!(!text.contains("first"));
}

#[test]
fn removing_the_block_keeps_the_rest_or_the_file_desk_made_goes() {
    use desk_core::site::remove_env_block;
    let dir = TempDir::new();
    let (_, site) = workspace_site(dir.path());
    write_env_block(&site, "secret").unwrap();
    remove_env_block(&site).unwrap();
    assert!(!env_path(&site).exists());

    std::fs::write(env_path(&site), "A=1\n").unwrap();
    write_env_block(&site, "secret").unwrap();
    remove_env_block(&site).unwrap();
    assert_eq!(std::fs::read_to_string(env_path(&site)).unwrap(), "A=1\n");
}

#[test]
fn forgetting_the_setup_keeps_the_secrets_and_drops_the_uploads() {
    use desk_core::site::forget_setup;
    let dir = TempDir::new();
    let (home, site) = workspace_site(dir.path());
    let postgres = Postgres::with("bin".into(), home.postgres_dir(), 5480);
    let valkey = Valkey::with("v", 5481, home.root().join("valkey"));
    let mut stored = Stored::load(&home, &site.name).unwrap();
    let values = Values::new(&home, &site, &postgres, &valkey, &mut stored).unwrap();
    stored.set("SETUP", "done").unwrap();
    stored.set("SHADE_API_TOKEN", "shd_x").unwrap();
    fixtures::write(&home.site_dir(&site.name), "uploads/a.png", "x");

    forget_setup(&home, &site.name, &mut stored).unwrap();
    let stored = Stored::load(&home, &site.name).unwrap();
    assert!(!stored.is_set_up());
    assert_eq!(stored.build_token(), None);
    assert!(!home.site_dir(&site.name).join("uploads").exists());
    let again = Values::new(
        &home,
        &site,
        &postgres,
        &valkey,
        &mut Stored::load(&home, &site.name).unwrap(),
    )
    .unwrap();
    assert_eq!(again.app_secret, values.app_secret);
}

#[test]
fn a_workspace_gets_the_sample_site_once() {
    let dir = TempDir::new();
    let (home, site) = workspace_site(dir.path());
    // A stand-in for the workspace's script: it notes what it was given (the password only as its length).
    fixtures::write(
        &site.folder,
        "scripts/screenshots/sample.mjs",
        "import { appendFileSync } from 'node:fs'\nconst e = process.env\nappendFileSync('seeded.txt', `${e.SHADE_API_URL} ${e.SHADE_DASH_URL} ${e.SHADE_SITE_URL} ${e.SHADE_ADMIN_EMAIL} ${e.SHADE_ADMIN_PASSWORD.length}\n`)\n",
    );
    write_env_block(&site, "0123456789abcdef0123456789abcdef").unwrap();
    let postgres = Postgres::with("bin".into(), home.postgres_dir(), 5480);
    let valkey = Valkey::with("v", 5481, home.root().join("valkey"));
    let mut stored = Stored::load(&home, &site.name).unwrap();
    let values = Values::new(&home, &site, &postgres, &valkey, &mut stored).unwrap();

    values.seed(&mut stored).unwrap();
    values.seed(&mut stored).unwrap();
    let seeded = std::fs::read_to_string(site.folder.join("seeded.txt")).unwrap();
    assert_eq!(
        seeded,
        "http://localhost:5500 http://dash.ws.localhost:4780 http://ws.localhost:4780 admin@example.org 32\n"
    );
    assert!(
        std::fs::read_to_string(home.logs_dir("ws").join("setup.log"))
            .unwrap()
            .contains("sample site")
    );
}

#[test]
fn linked_plugins_join_the_sites_own() {
    let dir = TempDir::new();
    let (_, mut site) = workspace_site(dir.path());
    let own = desk_core::site::dev_modules(&site).unwrap();
    let module = dir.path().join("my-module");
    site.modules.push(module.clone());
    let all = desk_core::site::dev_modules(&site).unwrap();
    assert_eq!(all, format!("{own},{}", module.display()));
}

#[test]
fn the_api_watches_the_sites_sources_and_never_their_dependencies() {
    let dir = TempDir::new();
    let (home, site) = workspace_site(dir.path());
    let shade = site.folder.join("shade");
    for file in [
        "apps/api/src/server.ts",
        "apps/api/node_modules/dep/index.js",
        "apps/api/test/x.test.ts",
        "shade/kernel/a.ts",
        "shade/node_modules/dep/index.js",
        "shade/module-sdk/src/b.ts",
        "shade/module-sdk/node_modules/dep/index.js",
        "packages/render/src/c.ts",
        "packages/render/dist/c.js",
    ] {
        fixtures::write(&shade, file, "");
    }
    let postgres = Postgres::new(home.postgres_dir());
    let valkey = Valkey::new(home.root().join("valkey"));
    let mut stored = Stored::load(&home, &site.name).unwrap();
    let values = Values::new(&home, &site, &postgres, &valkey, &mut stored).unwrap();
    let watched: Vec<String> = values
        .watch_paths()
        .iter()
        .map(|path| {
            path.strip_prefix(&site.folder)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert_eq!(
        watched,
        [
            "shade/apps/api/package.json",
            "shade/apps/api/src",
            "shade/shade/kernel",
            "shade/shade/module-sdk/src",
            "shade/packages/render/src",
            "shade/../modules/website/module.ts",
        ]
    );
}

#[test]
fn each_starters_dev_server_runs_on_the_sites_port_only() {
    use desk_core::site::dev_server;
    let manifest = |dependency: &str| serde_json::json!({ "dependencies": { dependency: "1.0.0", "react": "19.0.0" } });
    let astro = dev_server(&manifest("astro")).unwrap();
    assert_eq!((astro.package, astro.bin), ("astro", "astro"));
    assert_eq!(astro.args(5502), ["dev", "--port", "5502", "--host", "127.0.0.1"]);
    let next = dev_server(&manifest("next")).unwrap();
    assert_eq!(next.args(5502), ["dev", "--port", "5502", "--hostname", "127.0.0.1"]);
    assert_eq!(dev_server(&manifest("nuxt")).unwrap().package, "nuxt");
    // SvelteKit runs on Vite, which would move to another port when its own is taken.
    let sveltekit =
        dev_server(&serde_json::json!({ "devDependencies": { "@sveltejs/kit": "3.0.0", "vite": "8.0.0" } })).unwrap();
    assert_eq!((sveltekit.package, sveltekit.bin), ("vite", "vite"));
    assert_eq!(
        sveltekit.args(5502),
        ["dev", "--port", "5502", "--strictPort", "--host", "127.0.0.1"]
    );
    assert!(dev_server(&manifest("gatsby")).is_none());
}

/// How often the fake API wrote its start into `starts.txt`.
fn starts(file: &Path) -> usize {
    std::fs::read_to_string(file).map_or(0, |text| text.lines().count())
}

/// Waits up to 20 seconds for `count` starts.
fn wait_for_starts(file: &Path, count: usize) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while starts(file) < count && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(
        starts(file),
        count,
        "the API started {} times, not {count}",
        starts(file)
    );
}

/// The API watcher (`API_WATCH`) running on a workspace site's fake API, which notes each start in `starts.txt` in its
/// folder: the child process to stop, that file, and a source to change.
fn spawn_api_watch(dir: &Path) -> (std::process::Child, std::path::PathBuf, std::path::PathBuf) {
    let (home, site) = workspace_site(dir);
    let shade = site.folder.join("shade");
    let source = shade.join("shade/kernel/a.ts");
    fixtures::write(&shade, "shade/kernel/a.ts", "export const a = 1\n");
    // The fake API notes each start, then keeps running as the real one does.
    fixtures::write(
        &shade,
        "apps/api/src/server.ts",
        "import { appendFileSync } from 'node:fs'\nappendFileSync('starts.txt', 'started\\n')\nsetInterval(() => {}, 1000)\n",
    );
    let postgres = Postgres::new(home.postgres_dir());
    let valkey = Valkey::new(home.root().join("valkey"));
    let mut stored = Stored::load(&home, &site.name).unwrap();
    let api = Values::new(&home, &site, &postgres, &valkey, &mut stored)
        .unwrap()
        .api();
    let starts_file = api.cwd.join("starts.txt");
    let child = std::process::Command::new(&api.program)
        .args(&api.args)
        .current_dir(&api.cwd)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    (child, starts_file, source)
}

/// Stops the watcher child, on Windows through `taskkill` so its own child goes too.
fn stop_api_watch(mut child: std::process::Child) {
    let pid = child.id();
    if cfg!(windows) {
        let _ = std::process::Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .output();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn the_api_restarts_when_a_source_changes_and_never_when_one_is_read() {
    let dir = TempDir::new();
    let (child, starts_file, source) = spawn_api_watch(dir.path());
    let result = std::panic::catch_unwind(|| {
        wait_for_starts(&starts_file, 1);
        std::thread::sleep(std::time::Duration::from_millis(500));
        // Windows reports a read of a file whose last access is old as a change (last-access updates are on by
        // default on many drives): another process reading SHADE's sources must not restart the API.
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 86_400);
        std::fs::File::options()
            .write(true)
            .open(&source)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_accessed(old))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::read(&source).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        assert_eq!(starts(&starts_file), 1, "a read restarted the API");
        // A real change does.
        std::fs::write(&source, "export const a = 2\n").unwrap();
        wait_for_starts(&starts_file, 2);
    });
    stop_api_watch(child);
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn a_burst_of_changes_restarts_the_api_once() {
    let dir = TempDir::new();
    let (child, starts_file, source) = spawn_api_watch(dir.path());
    let result = std::panic::catch_unwind(|| {
        wait_for_starts(&starts_file, 1);
        // An editor writing several files at once: each change waits for a quiet spell, so one restart follows.
        for value in 2..=5 {
            std::fs::write(&source, format!("export const a = {value}\n")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        wait_for_starts(&starts_file, 2);
        // Longer than the debounce and the minimum interval between restarts: nothing more starts.
        std::thread::sleep(std::time::Duration::from_millis(3500));
        assert_eq!(starts(&starts_file), 2, "a burst restarted the API more than once");
    });
    stop_api_watch(child);
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn the_token_is_read_from_create_tokens_json_and_never_repeated() {
    let printed = r#"{"id":"k1","token":"shd_abc123","prefix":"shd_ab","kind":"build","name":"Shade Desk frontend","member":{"id":"t1","email":"admin@example.org"},"expiresAt":null}"#;
    assert_eq!(token_from(printed).unwrap(), "shd_abc123");
    for wrong in [
        "shd_abc123",
        r#"{"token":""}"#,
        r#"{"token":"shd_a b"}"#,
        r#"{"id":"k1"}"#,
        "",
    ] {
        let error = token_from(wrong).unwrap_err();
        assert_eq!(error.0, "create-token printed something other than a token");
    }
}

#[test]
fn the_owner_code_is_read_from_the_apis_log() {
    let block = "=================== SHADE: CREATE THE OWNER ACCOUNT ===================\n\
                 Open https://dash.ws.localhost:4780/create-owner and enter this code to create the owner account: ABCD-EFGH-JKLM\n";
    assert_eq!(owner_code_in(block).as_deref(), Some("ABCD-EFGH-JKLM"));
    // The last code printed wins, should the block repeat.
    let repeated = format!("{block}\nsome other line\nenter this code to create the owner account: MNOP-QRST-UVWX\n");
    assert_eq!(owner_code_in(&repeated).as_deref(), Some("MNOP-QRST-UVWX"));
    for wrong in [
        "",
        "no code here",
        "enter this code to create the owner account: ABCD-EFGH-JKL", // too short
        "enter this code to create the owner account: ABCD-EFGH-JKLMN", // too long
        "enter this code to create the owner account: ABCD-EFGH-JK!", // not base32
    ] {
        assert_eq!(owner_code_in(wrong), None, "{wrong}");
    }
}

fn status(json: &str) -> Status {
    serde_json::from_str(json).unwrap()
}

#[test]
fn shades_status_says_what_is_not_well() {
    let well = status(
        r#"{"ok":true,"database":{"ok":true,"message":"The database answered."},"migrations":{"ok":true,"core":[],"modules":{}},"worker":{"ok":true,"lastSeenAt":"2026-11-26T11:59:55.000Z","worker":"w1"},"modules":{"ok":true,"loaded":["shop"],"leftOut":[]}}"#,
    );
    assert_eq!(status_problems(&well), None);

    let pending = status(
        r#"{"ok":false,"database":{"ok":true,"message":"The database answered."},"migrations":{"ok":false,"core":["0001_a"],"modules":{"shop":["0002_stock"]}},"worker":{"ok":false,"lastSeenAt":null,"worker":null},"modules":{"ok":false,"loaded":[],"leftOut":["shop","blog"]}}"#,
    );
    assert_eq!(
        status_problems(&pending).unwrap(),
        "migrations: 2 pending (core: 0001_a, shop: 0002_stock); worker: no heartbeat yet; modules: left out: shop, blog"
    );

    // A part SHADE could not read says why.
    let down = status(
        r#"{"ok":false,"database":{"ok":false,"message":"Cannot reach the database"},"migrations":{"ok":false,"message":"Not read: the database did not answer."},"worker":{"ok":false,"lastSeenAt":"2026-11-26T11:57:00.000Z","worker":"w1"},"modules":{"ok":false,"message":"Not read: the database did not answer."}}"#,
    );
    assert_eq!(
        status_problems(&down).unwrap(),
        "database: Cannot reach the database; migrations: Not read: the database did not answer.; \
         worker: no heartbeat since 2026-11-26T11:57:00.000Z; modules: Not read: the database did not answer."
    );
}

#[test]
fn a_rotation_keeps_the_previous_secret_until_it_ends() {
    let dir = TempDir::new();
    let (home, site) = workspace_site(dir.path());
    let postgres = Postgres::with("bin".into(), home.postgres_dir(), 5480);
    let valkey = Valkey::with("v", 5481, home.root().join("valkey"));
    let mut stored = Stored::load(&home, &site.name).unwrap();
    let before = Values::new(&home, &site, &postgres, &valkey, &mut stored).unwrap();
    assert!(!env(&before.api(), "APP_SECRET").is_empty());
    assert!(!before.api().env.iter().any(|(key, _)| key == "APP_SECRET_PREVIOUS"));

    stored.begin_rotation().unwrap();
    assert!(stored.rotating());
    let during = Values::new(&home, &site, &postgres, &valkey, &mut stored).unwrap();
    assert_ne!(during.app_secret, before.app_secret);
    assert_eq!(env(&during.api(), "APP_SECRET_PREVIOUS"), before.app_secret);

    // Unfinished, it is tried again with the same two.
    stored.begin_rotation().unwrap();
    let again = Values::new(
        &home,
        &site,
        &postgres,
        &valkey,
        &mut Stored::load(&home, &site.name).unwrap(),
    )
    .unwrap();
    assert_eq!(again.app_secret, during.app_secret);

    stored.end_rotation().unwrap();
    let after = Values::new(
        &home,
        &site,
        &postgres,
        &valkey,
        &mut Stored::load(&home, &site.name).unwrap(),
    )
    .unwrap();
    assert_eq!(after.app_secret, during.app_secret);
    assert!(!after.api().env.iter().any(|(key, _)| key == "APP_SECRET_PREVIOUS"));
}

/// SHADE's `queue`, as far as Desk reads it: its arguments echoed as the report's `since`, and a run again refused for
/// any job but `ok-job`.
const FAKE_QUEUE: &str = r#"const args = process.argv.slice(2)
const at = args.indexOf('--run-again')
if (at < 0) {
  console.log(JSON.stringify({ since: args.join(' '), queues: [], failed: [] }))
} else {
  const ok = args[at + 1] === 'ok-job'
  console.log(JSON.stringify(ok ? { ok, id: args[at + 1] } : { ok, message: 'This delivery did not give up' }))
  process.exitCode = ok ? 0 : 1
}
"#;

#[test]
fn the_queue_is_read_and_a_job_run_again_through_shades_command() {
    let dir = TempDir::new();
    let (home, site) = workspace_site(dir.path());
    fixtures::write(&site.folder, "shade/apps/api/src/console/queue.ts", FAKE_QUEUE);
    let postgres = Postgres::with("bin".into(), home.postgres_dir(), 5480);
    let valkey = Valkey::with("v", 5481, home.root().join("valkey"));
    let mut stored = Stored::load(&home, &site.name).unwrap();
    let values = Values::new(&home, &site, &postgres, &valkey, &mut stored).unwrap();
    assert_eq!(values.queue_report(30).unwrap().since, "--days 30 --json");
    assert!(values.queue_report(31).is_err(), "refused before SHADE is asked");
    values.run_job_again("ok-job").unwrap();
    let refused = values.run_job_again("other-job").unwrap_err();
    assert!(refused.0.contains("did not give up"), "{}", refused.0);
    assert!(values.run_job_again("--days").is_err(), "no option for an id");
}
