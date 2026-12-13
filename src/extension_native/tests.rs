//! ExtensionNative.swift and HostPipeTests.swift.
use super::*;

#[test]
fn only_registered_origins_and_valid_names() {
    let dir = gio::glib::mkdtemp(std::env::temp_dir().join("native-XXXXXX")).unwrap();
    let folders = [dir.clone(), dir.join("other")];
    std::fs::create_dir(&folders[1]).unwrap();
    for bad in ["", ".a", "a.", "a..b", "../a", "A", "a-b"] {
        assert_eq!(
            host_in(bad, "abc", &folders).unwrap_err(),
            "Invalid native messaging host name"
        );
    }
    let file = dir.join("org.a_2.json");
    let manifest = json!({"path":"host","allowed_origins":["chrome-extension://abc/"]});
    std::fs::write(&file, manifest.to_string()).unwrap();
    std::os::unix::fs::symlink("/bin/true", dir.join("host")).unwrap();
    assert_eq!(
        host_in("org.a_2", "abc", &folders).unwrap(),
        dir.join("host")
    );
    std::fs::write(
        folders[1].join("org.a_2.json"),
        json!({"path":"/bin/true","allowed_origins":["chrome-extension://def/"]}).to_string(),
    )
    .unwrap();
    assert_eq!(
        host_in("org.a_2", "def", &folders).unwrap_err(),
        "Access to the specified native messaging host is forbidden."
    );
    std::fs::write(file, "invalid").unwrap();
    assert_eq!(
        host_in("org.a_2", "def", &folders).unwrap(),
        PathBuf::from("/bin/true")
    );
    std::fs::remove_dir_all(dir).unwrap();
}
