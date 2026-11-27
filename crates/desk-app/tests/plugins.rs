use desk_app::plugins::Plugins;
use desk_core::plugin_dev;

#[test]
fn the_daemons_plugins_come_to_the_window_whole() {
    let plugins = Plugins::from(plugin_dev::Plugins {
        own: vec![plugin_dev::Plugin {
            name: "website".into(),
            folder: "C:/w/plugins/website".into(),
            loaded: Some(true),
            problems: None,
            build: None,
        }],
        linked: vec![plugin_dev::Plugin {
            name: "notes".into(),
            folder: "C:/mine/notes".into(),
            loaded: None,
            problems: Some(vec![plugin_dev::Problem {
                message: "bad".into(),
                file: Some("plugin.ts".into()),
                line: Some(3),
            }]),
            build: Some(plugin_dev::Build {
                at: "2026-11-27T10:00:00.000Z".into(),
                file: "plugin.ts".into(),
                failed: true,
                said: vec!["Failed running 'src/server.ts'".into()],
                error_file: Some("server/service.ts".into()),
                error_line: Some(19),
            }),
        }],
    });
    assert_eq!(plugins.own[0].loaded, Some(true));
    let linked = &plugins.linked[0];
    let problem = &linked.problems.as_ref().unwrap()[0];
    assert_eq!((problem.file.as_deref(), problem.line), (Some("plugin.ts"), Some(3)));
    let build = linked.build.as_ref().unwrap();
    assert!(build.failed && build.error_line == Some(19));
}
