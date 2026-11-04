//! How an interior load is judged, as plain data, so the rules are testable with no GPU and no
//! client (`[TEST-072]`). `engine.rs` gathers the facts from the engine each frame.

/// What the engine's asset server says about one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileState {
    Loading,
    Loaded,
    Failed,
}

/// Where a load stands after this frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Wait,
    Ready,
    /// The file that could not be used, for `RenderEvent::AssetFailed` (`[PRES-013]`).
    Failed(String),
}

/// What a load has to look at once the map is set.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Facts<'a> {
    pub wdt_path: &'a str,
    pub wdt: FileState,
    /// A WMO-only map's one building, once the WDT has named it.
    pub wmo: Option<(&'a str, FileState)>,
    /// The engine's `WorldLoadProgress` has latched complete and has no backlog.
    pub presentable: bool,
}

/// The failure checks come first. The engine counts a failed WMO as spawned, so a map whose only
/// building failed would otherwise read as complete, and it streams on with no WDT.
pub(crate) fn judge(facts: &Facts) -> Outcome {
    if facts.wdt == FileState::Failed {
        return Outcome::Failed(facts.wdt_path.to_owned());
    }
    if let Some((path, FileState::Failed)) = facts.wmo {
        return Outcome::Failed(path.to_owned());
    }
    if facts.wdt == FileState::Loaded && facts.presentable {
        Outcome::Ready
    } else {
        Outcome::Wait
    }
}

/// The WDT of a map directory from `Map.dbc`, as the engine asks for it.
pub(crate) fn wdt_path(dir: &str) -> String {
    format!("World/Maps/{dir}/{dir}.wdt")
}

/// Whether two client paths name the same file: the client's are case-insensitive, and a WDT
/// writes backslashes where content writes slashes.
pub(crate) fn same_client_path(a: &str, b: &str) -> bool {
    let normal = |path: &str| path.replace('\\', "/").to_ascii_lowercase();
    normal(a) == normal(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WDT: &str = "World/Maps/DeadminesInstance/DeadminesInstance.wdt";
    const WMO: &str = "world/wmo/dungeon/az_deadmines/az_deadmines_b.wmo";

    fn facts() -> Facts<'static> {
        Facts {
            wdt_path: WDT,
            wdt: FileState::Loaded,
            wmo: Some((WMO, FileState::Loaded)),
            presentable: true,
        }
    }

    // [PRES-012] The interior is ready once the engine says the whole map is presentable.
    #[test]
    fn a_presentable_map_is_ready() {
        assert_eq!(judge(&facts()), Outcome::Ready);
    }

    #[test]
    fn it_waits_for_the_wdt_and_the_engine() {
        let wdt_loading = Facts {
            wdt: FileState::Loading,
            ..facts()
        };
        assert_eq!(judge(&wdt_loading), Outcome::Wait);
        let not_presentable = Facts {
            presentable: false,
            ..facts()
        };
        assert_eq!(judge(&not_presentable), Outcome::Wait);
    }

    // A map of tiles names no WMO, and the engine's progress is all there is to go on.
    #[test]
    fn a_map_with_no_global_wmo_is_ready_on_progress_alone() {
        let tiles = Facts {
            wmo: None,
            ..facts()
        };
        assert_eq!(judge(&tiles), Outcome::Ready);
    }

    // [PRES-013] A failed file names itself, even where the engine would call the map complete.
    #[test]
    fn a_failed_file_fails_the_load_over_a_complete_map() {
        let no_wdt = Facts {
            wdt: FileState::Failed,
            ..facts()
        };
        assert_eq!(judge(&no_wdt), Outcome::Failed(WDT.to_owned()));
        let no_wmo = Facts {
            wmo: Some((WMO, FileState::Failed)),
            ..facts()
        };
        assert_eq!(judge(&no_wmo), Outcome::Failed(WMO.to_owned()));
    }

    #[test]
    fn the_wdt_path_is_the_engines() {
        assert_eq!(wdt_path("DeadminesInstance"), WDT);
    }

    #[test]
    fn client_paths_compare_without_case_or_slash_direction() {
        assert!(same_client_path(
            "WORLD\\wmo\\Dungeon\\az_deadmines\\AZ_Deadmines_b.wmo",
            WMO
        ));
        assert!(!same_client_path("World/wmo/Other.wmo", WMO));
    }
}
