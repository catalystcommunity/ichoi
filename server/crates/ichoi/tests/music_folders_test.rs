mod common;

use ichoi::db::{models, store};
use ichoi::scan;
use libichoi::csil::{
    services::{AdminService, LibraryService},
    types::*,
};
use lofty::{
    config::WriteOptions,
    prelude::*,
    tag::{Tag, TagType},
};

#[test]
fn collection_selection_changes_browsing_and_preserves_track_identity() {
    let (mut app, pool) = common::test_app();
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    std::sync::Arc::make_mut(&mut app.config).music_dir = Some(root.to_owned());
    let words = vec!["misc".into(), "cd".into()];
    let scan = || {
        scan::scan_library(
            &mut pool.get().unwrap(),
            "lib:music",
            root,
            None,
            true,
            true,
            &words,
        )
        .unwrap()
    };
    let set = |key: &str, value: &str| {
        app.set_setting(
            &common::ctx_admin("owner"),
            SetSettingRequest {
                key: key.into(),
                value: value.into(),
            },
        )
    };
    let detail = |path: &str, release_heading| {
        app.get_music_folder(
            &common::ctx_anon(),
            MusicFolder {
                path: path.into(),
                release_heading,
            },
        )
    };
    let song = |path: &str, artist: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        common::wav(&path);
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_artist(artist.into());
        tag.set_title(path.file_stem().unwrap().to_str().unwrap().into());
        tag.save_to_path(&path, WriteOptions::default()).unwrap();
        path
    };
    store::upsert_library(
        &mut pool.get().unwrap(),
        &models::Library {
            id: "lib:music".into(),
            kind: "music".into(),
            path: root.to_str().unwrap().into(),
        },
    )
    .unwrap();
    let loose = "OC%_Remix/misc/Solo.wav";
    song(loose, "Remixer");
    song("OC%_Remix/misc/Soundtrack/CD1/Theme.wav", "Composer");
    song("Elsewhere/misc/Other.wav", "Other singer");
    image::RgbImage::from_pixel(256, 256, image::Rgb([10, 40, 80]))
        .save(root.join("OC%_Remix/misc/Soundtrack/cover.png"))
        .unwrap();

    std::fs::write(root.join("OC%_Remix/misc/AlbumArtSmall.jpg"), b"unrelated").unwrap();
    scan();
    let track = || {
        store::track_by_library_root_path(&mut pool.get().unwrap(), "lib:music", loose)
            .unwrap()
            .unwrap()
    };
    let original = track();
    assert!(original.album_id.is_some());
    std::fs::write(root.join("queue.m3u"), format!("#EXTM3U\n{loose}\n")).unwrap();
    store::upsert_playlist(
        &mut pool.get().unwrap(),
        &models::Playlist {
            id: "saved".into(),
            name: "Saved queue".into(),
            owner: None,
            root_relative_path: "queue.m3u".into(),
            visibility: "public".into(),
        },
    )
    .unwrap();
    let key = "music_collection_folders";
    assert_eq!(set(key, "../outside").unwrap_err().code, 400);
    assert_eq!(
        app.set_setting(
            &common::ctx_user("listener"),
            SetSettingRequest {
                key: key.into(),
                value: "oc".into()
            }
        )
        .unwrap_err()
        .code,
        403
    );
    set(key, "OC%_Remix/misc\nElsewhere/misc").unwrap();
    set("music_release_headings", "OC%_Remix").unwrap();
    let new_path = song("OC%_Remix/misc/New.wav", "Second remixer");
    let imported = scan::index_imported_file(
        &mut pool.get().unwrap(),
        "lib:music",
        root,
        &new_path,
        true,
        &words,
    )
    .unwrap();
    assert!(imported.album_id.is_none());
    for _ in 0..2 {
        assert_eq!(scan().tracks, 4);
        let members = detail("OC%_Remix/misc", false).unwrap().tracks;
        assert_eq!(members.len(), 2);
        assert_eq!(members[0].id, imported.id);
        assert_eq!(members[1].id, original.id);
        assert_eq!(members[1].artist_name.as_deref(), Some("Remixer"));
        assert_eq!(members[1].title, "Solo");
        assert_eq!(members[1].disc_no, None);
        assert!(members.iter().all(|t| t.album_id.is_none()));
        assert_eq!(detail("Elsewhere/misc", false).unwrap().tracks.len(), 1);
        let releases = detail("OC%_Remix", true).unwrap().albums;
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].title, "Soundtrack");
        assert!(releases[0].has_cover_art);
        let album = app
            .get_album(
                &common::ctx_anon(),
                AlbumRequest {
                    album_id: releases[0].id.clone(),
                },
            )
            .unwrap();
        assert_eq!(album.tracks[0].artist_name.as_deref(), Some("Composer"));
        assert_eq!(album.tracks[0].disc_no, Some(1));
        assert_eq!(
            store::count_albums(&mut pool.get().unwrap(), "lib:music").unwrap(),
            1
        );
    }
    let saved = app
        .get_playlist(
            &common::ctx_anon(),
            PlaylistRequest {
                playlist_id: "saved".into(),
            },
        )
        .unwrap();
    assert_eq!(saved.tracks[0].id, original.id);
    assert_eq!(saved.tracks[0].artist_name.as_deref(), Some("Remixer"));
    let search = app
        .search(
            &common::ctx_anon(),
            SearchRequest {
                query: "Remixer".into(),
                library: None,
                limit: None,
            },
        )
        .unwrap();
    assert_eq!(search.tracks.len(), 2);
    set(key, "Elsewhere/misc").unwrap();
    scan();
    assert_eq!(detail("OC%_Remix/misc", false).unwrap_err().code, 404);
    assert_eq!(track().id, original.id);
    assert_eq!(track().album_id, original.album_id);
}
