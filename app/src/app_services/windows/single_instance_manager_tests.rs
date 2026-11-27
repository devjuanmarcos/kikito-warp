use std::collections::HashSet;

use super::profile_instance_name;

#[test]
fn production_instance_names_remain_compatible_with_installer_and_uri_clients() {
    for base in ["Local\\WarpOss_SingleInstance", "WarpOss_URI_CHANNEL"] {
        assert_eq!(profile_instance_name(base, None), base);
        assert_ne!(profile_instance_name(base, Some("git-parity")), base);
    }
}

#[test]
fn development_profiles_have_distinct_pipe_safe_names() {
    let profiles = ["", "git/parity", "git\\parity", "git_parity", "git%2Fparity", "paridade-ç"];
    let names = profiles.map(|profile| profile_instance_name("WarpOss_URI_CHANNEL", Some(profile)));
    assert_eq!(names.iter().collect::<HashSet<_>>().len(), profiles.len());
    for name in names {
        assert!(!name.contains(['\\', '/']));
        assert!(name.is_ascii());
    }
}
