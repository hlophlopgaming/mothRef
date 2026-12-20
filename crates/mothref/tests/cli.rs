// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise the shipped binary, headlessly and without a Python installation.
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

struct Native {
    root: PathBuf,
    board: PathBuf,
}
impl Native {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("mothref-native-cli-{}", moth_scene::Uuid::now_v7()));
        fs::create_dir_all(&root).unwrap();
        Self {
            board: root.join("references with spaces.moth"),
            root,
        }
    }
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mothref"));
        command
            .env("MOTHREF_AGENT_DATA", self.root.join("recovery"))
            .env("PATH", "")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY");
        command
    }
    fn invoke(&self, args: &[&str]) -> Output {
        self.command().arg("--json").args(args).output().unwrap()
    }
    fn op(&self, name: &str, args: &[&str]) -> Value {
        let output = self
            .command()
            .arg("--json")
            .arg(name)
            .arg(&self.board)
            .args(args)
            .output()
            .unwrap();
        success(output)
    }
    fn info(&self) -> Value {
        self.op("info", &[])["results"][0].clone()
    }
    fn image(&self) -> PathBuf {
        corpus("images/rows.png")
    }
    fn agent(&self, requests: &[Value]) -> Output {
        let mut child = self
            .command()
            .arg("--agent")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        {
            let mut stdin = child.stdin.take().unwrap();
            for request in requests {
                serde_json::to_writer(&mut stdin, request).unwrap();
                stdin.write_all(b"\n").unwrap();
            }
        }
        child.wait_with_output().unwrap()
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn success(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    reply
}
fn failure(output: Output) -> Value {
    assert!(
        !output.status.success(),
        "unexpected success: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(reply["ok"], false);
    reply
}
fn corpus(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus")
        .join(path)
}
fn separate(a: &Value, b: &Value) -> bool {
    let a: [f64; 4] = serde_json::from_value(a.clone()).unwrap();
    let b: [f64; 4] = serde_json::from_value(b.clone()).unwrap();
    a[0] + a[2] <= b[0] + 0.001
        || b[0] + b[2] <= a[0] + 0.001
        || a[1] + a[3] <= b[1] + 0.001
        || b[1] + b[3] <= a[1] + 0.001
}
fn read_json(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn subcommand_help_works_without_a_leading_flag() {
    let output = Native::new()
        .command()
        .args(["add", "--help"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(
        help.contains("Usage:") && help.contains(" add [OPTIONS]"),
        "{help}"
    );
}

#[test]
fn native_help_and_catalog_cover_the_compiled_actions() {
    let cli = Native::new();
    let output = cli.command().arg("--help").output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("arrange") && help.contains("batch") && help.contains("--agent"));
    let catalog = success(cli.invoke(&["commands"]));
    let catalog = &catalog["results"][0];
    let actual = success(cli.invoke(&["capabilities"]));
    let actions = actual["results"][0]["gui_actions"].as_array().unwrap();
    let mappings = catalog["gui_actions"].as_object().unwrap();
    assert_eq!(actions.len(), mappings.len());
    for action in actions {
        let entry = &mappings[action.as_str().unwrap()];
        if let Some(operation) = entry["operation"].as_str() {
            assert!(
                catalog["operations"].get(operation).is_some(),
                "{action}: unknown operation {operation}"
            );
        } else {
            assert!(
                entry["gui_only"]
                    .as_str()
                    .is_some_and(|reason| !reason.is_empty())
            );
        }
    }
    let documented: std::collections::BTreeSet<_> = catalog["operations"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, value)| value["cli_name"].as_str().unwrap_or(name).to_owned())
        .chain(std::iter::once("batch".to_owned()))
        .collect();
    let compiled: std::collections::BTreeSet<String> =
        serde_json::from_value(catalog["command_names"].clone()).unwrap();
    assert_eq!(
        documented, compiled,
        "Document every new typed operation/command"
    );
    assert!(
        catalog["agent_guide"]
            .as_str()
            .unwrap()
            .contains("mothref create")
    );
    for (name, _) in catalog["operations"].as_object().unwrap() {
        let output = cli
            .command()
            .args([name.as_str(), "--help"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn create_multiple_images_arrange_and_export_without_python() {
    let cli = Native::new();
    cli.op("create", &[]);
    let image = cli.image();
    let path = image.to_str().unwrap();
    let result = cli.op("add", &[path, path]);
    let first = &result["results"][0];
    let second = &result["results"][1];
    assert!(separate(
        &first["item"]["bounds"],
        &second["item"]["bounds"]
    ));
    cli.op("note", &["Reference notes"]);
    cli.op("arrange", &["--mode", "grid", "--gap", "24"]);
    let info = cli.info();
    assert_eq!(info["items_total"], 3);
    assert_eq!(info["coordinates"]["space"], "board");
    assert_eq!(cli.op("check", &[])["results"][0]["valid"], true);
    for extension in ["png", "svg", "pdf"] {
        let file = cli.root.join(format!("scene.{extension}"));
        cli.op("export", &[file.to_str().unwrap(), "--side", "320"]);
        let bytes = fs::read(&file).unwrap();
        match extension {
            "png" => {
                assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
                let decoded = moth_io::decode(&bytes, 320).unwrap();
                assert_eq!(*decoded.original.iter().max().unwrap(), 320);
                assert!(
                    decoded.mips[0]
                        .bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[3] > 0)
                );
                assert!(decoded.mips[0].bytes.windows(2).any(|p| p[0] != p[1]));
            }
            "svg" => {
                let svg = String::from_utf8(bytes).unwrap();
                assert!(
                    svg.contains("<svg") && svg.contains("<image") && svg.contains("Reference")
                );
            }
            _ => {
                assert!(bytes.starts_with(b"%PDF-") && bytes.ends_with(b"%%EOF\n"));
                assert!(bytes.windows(15).any(|w| w == b"/Subtype /Image"));
            }
        }
    }
    let id = first["id"].as_str().unwrap();
    let original = cli.root.join("original.png");
    cli.op(
        "export",
        &[original.to_str().unwrap(), "--kind", "original", "--id", id],
    );
    assert_eq!(fs::read(original).unwrap(), fs::read(&image).unwrap());
    let folder = cli.root.join("originals");
    cli.op("export", &[folder.to_str().unwrap(), "--kind", "originals"]);
    assert_eq!(
        fs::read_dir(&folder).unwrap().count(),
        info["blobs_total"].as_u64().unwrap() as usize
    );
    for entry in fs::read_dir(folder).unwrap() {
        assert_eq!(
            fs::read(entry.unwrap().path()).unwrap(),
            fs::read(&image).unwrap()
        );
    }
    let archive = cli.root.join("originals.zip");
    cli.op("export", &[archive.to_str().unwrap(), "--kind", "archive"]);
    let bytes = fs::read(&archive).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"));
    let original = fs::read(image).unwrap();
    assert!(bytes.windows(original.len()).any(|chunk| chunk == original));

    let imported = Native::new();
    imported.op("create", &[]);
    let result = imported.op(
        "import-zip",
        &[archive.to_str().unwrap(), "--images", "1,1"],
    );
    assert_eq!(result["results"][0]["imported_images"], 1);
    fs::remove_file(archive).unwrap();
    let info = imported.info();
    assert_eq!(info["items_total"], 1);
    assert_eq!(info["items"][0]["kind"], "image");
    let output = imported.root.join("recovered.png");
    imported.op(
        "export",
        &[
            output.to_str().unwrap(),
            "--kind",
            "original",
            "--id",
            info["items"][0]["id"].as_str().unwrap(),
        ],
    );
    assert_eq!(fs::read(output).unwrap(), original);
}

#[test]
fn pdf_range_import_saves_shared_original_and_exports_after_source_disappears() {
    let cli = Native::new();
    let original = cli.root.join("reference.pdf");
    fs::copy(corpus("pdf/rotated-vector.pdf"), &original).unwrap();
    cli.op("create", &[]);
    let result = cli.op(
        "import-pdf",
        &[original.to_str().unwrap(), "--pages", "2,1-2"],
    );
    assert_eq!(result["results"][0]["imported_pages"], 2);
    fs::remove_file(original).unwrap();
    let info = cli.info();
    assert_eq!(info["items_total"], 2);
    let items = info["items"].as_array().unwrap();
    assert_eq!(items[0]["kind"], "pdf-page");
    assert_eq!(items[0]["content"]["page"], 1);
    assert_eq!(items[1]["content"]["page"], 2);
    assert_eq!(items[0]["content"]["blob"], items[1]["content"]["blob"]);
    let board = moth_format::board::read(&mut fs::File::open(&cli.board).unwrap()).unwrap();
    assert_eq!(board.blobs.len(), 1);
    let file = cli.root.join("references.png");
    cli.op("export", &[file.to_str().unwrap(), "--side", "320"]);
    let image = moth_io::decode(&fs::read(file).unwrap(), 320).unwrap();
    assert!(
        image.mips[0]
            .bytes
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| { pixel[0] > 180 && pixel[1] < 60 && pixel[2] < 60 && pixel[3] == 255 })
    );
}

#[test]
fn composition_guides_persist_and_scene_export_is_opt_in() {
    let cli = Native::new();
    cli.op("create", &[]);
    let image = cli.image();
    let added = cli.op("add", &[image.to_str().unwrap()]);
    let id = added["results"][0]["id"].as_str().unwrap();
    cli.op(
        "edit",
        &[
            "--id",
            id,
            "--overlay",
            "spiral,16:9",
            "--overlay-turn",
            "1",
            "--overlay-mirror",
            "--overlay-inscribed",
            "--overlay-color",
            "0x17a5c3",
            "--overlay-opacity",
            "73",
        ],
    );
    let info = cli.info();
    let guide = &info["items"][0]["transform"]["composition"];
    assert_eq!(guide["guide"], "spiral");
    assert_eq!(guide["guides"], json!(["spiral", "16:9"]));
    assert_eq!(guide["color"], json!([23, 165, 195]));
    assert_eq!(guide["opacity"], 73);
    assert_eq!(guide["turn"], 1);
    assert_eq!(guide["mirror"], true);
    assert_eq!(guide["inscribed"], true);

    for enabled in [false, true] {
        let path = cli.root.join(format!("overlay-{enabled}.svg"));
        let mut args = vec![path.to_str().unwrap(), "--id", id, "--side", "256"];
        if enabled {
            args.push("--with-overlays");
        }
        cli.op("export", &args);
        let svg = fs::read_to_string(path).unwrap();
        assert_eq!(
            svg.contains(r##"stroke="#17a5c3" stroke-opacity="0.73""##),
            enabled
        );
    }
    cli.op("edit", &["--id", id, "--overlay", "off"]);
    cli.op("edit", &["--id", id, "--overlay", "cycle"]);
    assert_eq!(
        cli.info()["items"][0]["transform"]["composition"]["guide"],
        "spiral"
    );
    cli.op("edit", &["--id", id, "--overlay", "cycle"]);
    assert_eq!(
        cli.info()["items"][0]["transform"]["composition"]["guide"],
        "triangles"
    );
}

#[test]
fn export_groups_as_one_picture_or_one_edited_file_per_item() {
    let cli = Native::new();
    cli.op("create", &[]);
    let image = cli.image();
    let source = image.to_str().unwrap();
    let added = cli.op("add", &[source, source, source]);
    let results = added["results"].as_array().unwrap();
    let a = results[0]["id"].as_str().unwrap();
    let b = results[1]["id"].as_str().unwrap();
    cli.op("edit", &["--id", a, "--grayscale", "--overlay", "thirds"]);
    cli.op("edit", &["--id", b, "--overlay", "cross"]);
    let group = cli.op("group", &["--id", a, b, "--title", "Reference group"]);
    let group = group["results"][0]["id"].as_str().unwrap();
    let grouped = cli.root.join("group.svg");
    let explicit = cli.root.join("members.svg");
    for (path, ids) in [(&grouped, vec![group]), (&explicit, vec![a, b])] {
        let mut args = vec![
            path.to_str().unwrap(),
            "--with-overlays",
            "--side",
            "256",
            "--id",
        ];
        args.extend(ids);
        cli.op("export", &args);
    }
    let picture = fs::read_to_string(grouped).unwrap();
    assert_eq!(picture, fs::read_to_string(explicit).unwrap());
    assert_eq!(picture.matches("<image ").count(), 2);

    let directory = cli.root.join("edited");
    cli.op(
        "export",
        &[
            directory.to_str().unwrap(),
            "--kind",
            "edited-images",
            "--id",
            group,
            a,
            "--with-overlays",
            "--side",
            "64",
        ],
    );
    let images: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|file| fs::read(file.unwrap().path()).unwrap())
        .collect();
    assert_eq!(images.len(), 2);
    assert!(images.iter().all(|bytes| bytes.starts_with(b"\x89PNG")));
    assert_ne!(images[0], images[1]);
    let jpgs = cli.root.join("edited-jpeg");
    cli.op(
        "export",
        &[
            jpgs.to_str().unwrap(),
            "--kind",
            "edited-images",
            "--image-format",
            "jpeg",
            "--id",
            group,
            "--with-overlays",
            "--side",
            "64",
        ],
    );
    let images: Vec<_> = fs::read_dir(jpgs)
        .unwrap()
        .map(|file| file.unwrap().path())
        .collect();
    assert_eq!(images.len(), 2);
    for path in images {
        assert_eq!(path.extension().unwrap(), "jpg");
        assert!(fs::read(path).unwrap().starts_with(b"\xff\xd8"));
    }
}

#[test]
fn export_replaces_an_existing_file_only_when_requested() {
    let cli = Native::new();
    cli.op("create", &[]);
    cli.op("note", &["First export"]);
    let path = cli.root.join("same.svg");
    let destination = path.to_str().unwrap();
    cli.op("export", &[destination]);
    let first = fs::read(&path).unwrap();
    cli.op("note", &["Second export"]);
    let board = cli.board.to_str().unwrap();
    assert!(!cli.invoke(&["export", board, destination]).status.success());
    assert_eq!(fs::read(&path).unwrap(), first);
    cli.op("export", &[destination, "--overwrite"]);
    let replaced = fs::read_to_string(path).unwrap();
    assert!(replaced.contains("First export") && replaced.contains("Second export"));
}

#[test]
fn all_layout_modes_and_scene_edits_use_native_flags() {
    let cli = Native::new();
    cli.op("create", &[]);
    let image = cli.image();
    let added = cli.op("add", &[image.to_str().unwrap()]);
    let a = added["results"][0]["id"].as_str().unwrap().to_owned();
    // The board keeps where the image came from, as an absolute path.
    assert_eq!(
        added["results"][0]["item"]["source"]["file"],
        json!(std::path::absolute(&image).unwrap().to_str().unwrap())
    );
    assert_eq!(
        cli.op("pixel-info", &["--id", &a, "--point", "0.5,0.5"])["results"][0]["pixel"],
        json!([0, 0])
    );
    assert!(
        cli.op("sample", &["--id", &a, "--point", "0.5,0.5"])["results"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with('#')
    );
    let b = cli.op("note", &["caption"])["results"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for mode in ["horizontal", "vertical", "grid", "optimal"] {
        cli.op("arrange", &["--mode", mode]);
    }
    cli.op("arrange", &["--mode", "grid", "--order", "path"]);
    let card = cli.op("gamut", &["--id", &a, "--view", "shares", "--sort", "warm"]);
    let card = &card["results"][0]["item"];
    assert_eq!(card["kind"], "gamut");
    assert_eq!(card["content"]["image"], json!(a));
    assert_eq!(card["content"]["view"], 2);
    assert!(!card["content"]["colors"].as_array().unwrap().is_empty());
    // Given the card, the image is measured again and the card keeps its view.
    let card_id = card["id"].as_str().unwrap().to_owned();
    let again = cli.op("gamut", &["--id", &card_id]);
    assert_eq!(again["results"][0]["item"]["content"]["view"], 2);
    assert_eq!(again["results"][0]["item"]["content"]["sort"], 1);
    for mode in [
        "left",
        "right",
        "top",
        "bottom",
        "horizontal",
        "vertical",
        "stack",
    ] {
        cli.op("align", &["--mode", mode]);
    }
    for mode in ["width", "height", "size", "area"] {
        cli.op("normalize", &["--mode", mode]);
    }
    cli.op(
        "arrange",
        &[
            "--mode",
            "horizontal",
            "--count",
            "2",
            "--gap",
            "12",
            "--order",
            "name",
        ],
    );
    cli.op("scale", &["--factor", "0.5"]);
    cli.op("move", &["--by", "20,-30"]);
    cli.op(
        "edit",
        &[
            "--id",
            &a,
            "--rect",
            "-120,-70,80,160",
            "--rotation",
            "0.6",
            "--flip",
            "true,false",
            "--opacity",
            "0.8",
            "--grayscale",
            "true",
            "--sampling",
            "2",
            "--name",
            "renamed.png",
            "--content-scale",
            "2",
            "--content-offset",
            "0.1,0.2",
            "--content-rotation",
            "0.2",
        ],
    );
    cli.op(
        "edit",
        &[
            "--id",
            &b,
            "--text",
            "edited caption",
            "--note-font-size",
            "16",
            "--note-wrap",
            "true",
        ],
    );
    let group = cli.op("group", &["--id", &a, &b, "--title", "Group"])["results"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    cli.op(
        "group-edit",
        &[
            "--id",
            &group,
            "--title",
            "RGB group",
            "--color",
            "0x0112ab34",
        ],
    );
    let before = cli.info();
    let copies = cli.op("duplicate", &["--id", &group]);
    assert_eq!(
        copies["results"][0]["inserted"].as_array().unwrap().len(),
        3
    );
    for copy in copies["results"][0]["changed"].as_array().unwrap() {
        assert!(separate(&before["bounds"], &copy["bounds"]));
    }
    let ids = copies["results"][0]["inserted"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect::<Vec<_>>();
    let mut args = vec!["--id"];
    args.extend(ids);
    cli.op("delete", &args);
    cli.op("parent", &["--id", &b]);
    cli.op("ungroup", &["--id", &group]);
    for mode in ["raise", "lower", "top", "bottom"] {
        cli.op("order", &["--id", &a, "--mode", mode]);
    }
    for mode in ["scale", "normalize", "crop", "all"] {
        cli.op("reset", &["--id", &a, "--mode", mode]);
    }
    let info = cli.info();
    let transformed = info["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == a)
        .unwrap();
    assert_eq!(transformed["transform"]["grayscale"], true);
    assert_eq!(transformed["transform"]["sampling"], 2);
    assert!((transformed["transform"]["opacity"].as_f64().unwrap() - 0.8).abs() < 1e-6);
    assert_eq!(info["items_total"], 3, "image, note and gamut card");
    assert!(
        info["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["name"] == "renamed.png")
    );
}

#[test]
fn explicit_zero_coordinates_and_dry_run_are_preserved() {
    let cli = Native::new();
    cli.op("create", &[]);
    let a = cli.op("note", &["first", "--at", "0,0"]);
    let b = cli.op("note", &["second", "--at", "0,0"]);
    assert_eq!(
        a["results"][0]["item"]["rect"][0],
        b["results"][0]["item"]["rect"][0]
    );
    let id = a["results"][0]["id"].as_str().unwrap();
    let copied = cli.op("duplicate", &["--id", id, "--by", "0,0"]);
    assert_eq!(
        copied["results"][0]["changed"][0]["rect"],
        a["results"][0]["item"]["rect"]
    );
    let before = fs::read(&cli.board).unwrap();
    cli.op("note", &["discard", "--dry-run"]);
    assert_eq!(fs::read(&cli.board).unwrap(), before);
    assert_eq!(cli.info()["items_total"], 3);
}

#[test]
fn flags_errors_and_existing_destinations_never_save_changes() {
    let cli = Native::new();
    cli.op("create", &[]);
    let before = fs::read(&cli.board).unwrap();
    let bad = cli.invoke(&["move", cli.board.to_str().unwrap(), "--by", "NaN,2"]);
    assert!(failure(bad)["error"].as_str().unwrap().contains("finite"));
    let bad = cli.invoke(&[
        "edit",
        cli.board.to_str().unwrap(),
        "--id",
        "bad-id",
        "--rect",
        "0,0,10,10",
    ]);
    assert!(failure(bad)["error"].as_str().unwrap().contains("UUID"));
    failure(cli.invoke(&["create", cli.board.to_str().unwrap()]));
    assert_eq!(fs::read(&cli.board).unwrap(), before);
    let note = cli.op("note", &["safe"]);
    assert!(note["ok"].as_bool().unwrap());
    let export = cli.root.join("keep.svg");
    fs::write(&export, b"user output").unwrap();
    failure(cli.invoke(&[
        "export",
        cli.board.to_str().unwrap(),
        export.to_str().unwrap(),
    ]));
    assert_eq!(fs::read(export).unwrap(), b"user output");
    assert!(!success(cli.invoke(&["commands"]))["results"][0].is_null());
}

#[test]
fn batch_autosaves_and_raw_json_lines_keep_stateful_undo_redo() {
    let cli = Native::new();
    let batch = cli.root.join("script.json");
    fs::write(
        &batch,
        serde_json::to_vec(&json!([
            {"op":"create","path":cli.board}, {"op":"note","text":"batch note"},
            {"op":"undo"}, {"op":"redo"}, {"op":"info"}
        ]))
        .unwrap(),
    )
    .unwrap();
    let reply = success(cli.invoke(&["batch", batch.to_str().unwrap()]));
    assert_eq!(reply["results"][4]["items_total"], 1);
    assert_eq!(cli.info()["items_total"], 1);
    let raw = cli.root.join("raw.moth");
    let output = cli.agent(&[
        json!({"ops":[{"op":"create","path":raw},{"op":"note","text":"raw"}]}),
        json!({"ops":[{"op":"undo"},{"op":"info"}]}),
        json!({"ops":[{"op":"redo"},{"op":"save"},{"op":"check"}]}),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let replies: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[1]["results"][1]["items_total"], 0);
    assert_eq!(replies[2]["results"][2]["valid"], true);
    assert!(raw.is_file());
}

#[test]
fn failed_batch_and_raw_error_keep_unsaved_recovery() {
    let cli = Native::new();
    cli.op("create", &[]);
    let before = fs::read(&cli.board).unwrap();
    let script = cli.root.join("bad.json");
    fs::write(&script,serde_json::to_vec(&json!([{"op":"open","path":cli.board},{"op":"note","text":"recover me"},{"op":"move","delta":[1,2],"ids":["bad"]}])).unwrap()).unwrap();
    failure(cli.invoke(&["batch", script.to_str().unwrap()]));
    assert_eq!(fs::read(&cli.board).unwrap(), before);
    let journals = fs::read_dir(cli.root.join("recovery"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join("board.moth").is_file())
        .count();
    assert!(journals > 0);
    let output = cli.agent(&[json!({"ops":[{"op":"unknown"}]})]);
    assert!(!output.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["ok"],
        false
    );
}

#[test]
fn raw_transport_does_not_autosave_and_native_cli_handles_stdin_batches() {
    let cli = Native::new();
    let output = cli.agent(&[
        json!({"ops":[{"op":"create","path":cli.board},{"op":"note","text":"unsaved raw"}]}),
    ]);
    assert!(output.status.success());
    assert!(!cli.board.exists());
    let mut child = cli
        .command()
        .args(["--json", "batch", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(
        child.stdin.take().unwrap(),
        &json!({"ops":[{"op":"create","path":cli.board},{"op":"note","text":"stdin"}]}),
    )
    .unwrap();
    success(child.wait_with_output().unwrap());
    assert_eq!(cli.info()["items_total"], 1);
}

#[test]
fn foreign_boards_support_read_only_inspection_and_native_conversion() {
    for name in [
        "moth/v8.moth",
        "moth/v9.moth",
        "moth/v10.moth",
        "moth/v11.moth",
        "moth/v12.moth",
        "moth/v13.moth",
        "moth/v14.moth",
        "moth/v15.moth",
        "moth/v16.moth",
        "bee/tiny.bee",
        "pur/v2.1-redbar.pur",
    ] {
        let cli = Native::new();
        let source = corpus(name);
        let before = fs::read(&source).unwrap();
        let info = success(cli.invoke(&["info", source.to_str().unwrap()]));
        assert!(info["results"][0]["items_total"].as_u64().unwrap() > 0);
        success(cli.invoke(&[
            "open",
            source.to_str().unwrap(),
            "--output",
            cli.board.to_str().unwrap(),
        ]));
        assert_eq!(cli.op("check", &[])["results"][0]["valid"], true);
        assert_eq!(fs::read(source).unwrap(), before);
    }
}

#[test]
fn preview_bundles_report_native_pixels_world_coordinates_and_latest() {
    let cli = Native::new();
    cli.op("create", &[]);
    cli.op("note", &["Preview content", "--at", "-200,100"]);
    let root = cli.root.join("previews");
    let reply = cli.op("preview", &[root.to_str().unwrap(), "--side", "256"]);
    let bundle = &reply["results"][0];
    assert_eq!(bundle["protocol_version"], "preview-bundle/v1");
    assert_eq!(bundle["bundle_kind"], "capture");
    assert!(bundle["created_at"].as_str().unwrap().ends_with('Z'));
    let summary = read_json(bundle["_summary_path"].as_str().unwrap());
    let mapping = &bundle["artifacts"][0]["coordinates"];
    assert_eq!(summary["preview"], *mapping);
    let image = Path::new(bundle["_bundle_dir"].as_str().unwrap())
        .join(bundle["artifacts"][0]["path"].as_str().unwrap());
    let bytes = fs::read(image).unwrap();
    let decoded = moth_io::decode(&bytes, 256).unwrap();
    assert_eq!(mapping["pixel_size"], json!(decoded.original));
    assert_eq!(mapping["board_bounds"], summary["bounds"]);
    let latest = success(cli.invoke(&["preview-latest", root.to_str().unwrap()]));
    assert_eq!(latest["results"][0]["bundle_id"], bundle["bundle_id"]);
}

#[test]
fn invalid_image_url_fails_without_touching_board() {
    let cli = Native::new();
    cli.op("create", &[]);
    let before = fs::read(&cli.board).unwrap();
    failure(cli.invoke(&[
        "add",
        cli.board.to_str().unwrap(),
        "--url",
        "file:///etc/passwd",
    ]));
    assert_eq!(fs::read(&cli.board).unwrap(), before);
}

#[test]
fn url_download_uses_explicit_native_http_backend() {
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let bytes = fs::read(corpus("images/rows.png")).unwrap();
    let server = std::thread::spawn(move || {
        let (mut connection, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 4096];
        let _ = connection.read(&mut buffer).unwrap();
        write!(connection,"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).unwrap();
        connection.write_all(&bytes).unwrap();
    });
    let cli = Native::new();
    cli.op("create", &[]);
    cli.op(
        "add",
        &["--url", &format!("http://{address}/reference.png")],
    );
    server.join().unwrap();
    assert_eq!(cli.info()["items_total"], 1);
}

#[test]
fn auto_insert_accounts_for_rotation_groups_and_global_paginated_bounds() {
    let cli = Native::new();
    cli.op("create", &[]);
    let image = cli.image();
    let id = cli.op("add", &[image.to_str().unwrap()])["results"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    cli.op(
        "edit",
        &[
            "--id",
            &id,
            "--rect",
            "-120,-70,80,160",
            "--rotation",
            "0.6",
        ],
    );
    cli.op("group", &["--id", &id, "--title", "Existing"]);
    let before = cli.info();
    let added = cli.op("note", &["beside rotated group"]);
    assert!(separate(
        &before["bounds"],
        &added["results"][0]["item"]["bounds"]
    ));
    let after = cli.info();
    for item in before["items"].as_array().unwrap() {
        assert!(after["items"].as_array().unwrap().iter().any(|i| i == item));
    }
    let paged = cli.op("info", &["--offset", "1", "--limit", "1"]);
    assert_eq!(paged["results"][0]["bounds"], after["bounds"]);
    assert_eq!(paged["results"][0]["items"].as_array().unwrap().len(), 1);
    let added = cli.op("add", &[image.to_str().unwrap()]);
    assert!(separate(
        &after["bounds"],
        &added["results"][0]["item"]["bounds"]
    ));
}

#[test]
fn labels_and_lists_keep_their_kind_and_text_after_reopen() {
    let cli = Native::new();
    cli.op("create", &[]);
    cli.op("note", &["--kind", "label", "# Label"]);
    cli.op("note", &["--kind", "list", "First\nSecond"]);
    let info = cli.info();
    let items = info["items"].as_array().unwrap();
    assert_eq!(items[0]["transform"]["note_kind"], "label");
    assert_eq!(items[0]["transform"]["note_markup"], false);
    assert_eq!(items[0]["content"]["text"], "# Label");
    assert_eq!(items[1]["transform"]["note_kind"], "list");
    assert_eq!(items[1]["content"]["text"], "- First\n- Second");
}

#[test]
fn note_parent_and_heading_survive_reopen() {
    let cli = Native::new();
    cli.op("create", &[]);
    let added = cli.op("add", &[cli.image().to_str().unwrap()]);
    let image = added["results"][0]["id"].as_str().unwrap();
    let note = cli.op("note", &["--parent", image, "## Заголовок\n> Цитата"]);
    let group = note["results"][0]["item"]["parent"].as_str().unwrap();
    let heading = cli.op("note", &["--kind", "heading", "--parent", group, "Study"]);
    assert_eq!(
        heading["results"][0]["item"]["transform"]["note_kind"],
        "label"
    );
    let info = cli.info();
    assert_eq!(
        info["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["parent"] == group)
            .count(),
        3
    );
}

#[test]
fn note_color_survives_create_edit_and_reopen() {
    let cli = Native::new();
    cli.op("create", &[]);
    let note = cli.op("note", &["--note-color", "3", "study"]);
    let id = note["results"][0]["item"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(note["results"][0]["item"]["transform"]["note_color"], 3);
    cli.op("edit", &["--id", &id, "--note-color", "6"]);
    let reopened = cli.info();
    let item = reopened["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap();
    assert_eq!(item["transform"]["note_color"], 6);
}

#[test]
fn sticky_note_wraps_and_grows_at_the_same_width_after_edit() {
    let cli = Native::new();
    cli.op("create", &[]);
    let note = cli.op("note", &["short"]);
    let item = &note["results"][0]["item"];
    let id = item["id"].as_str().unwrap();
    let width = item["bounds"][2].as_f64().unwrap();
    let height = item["bounds"][3].as_f64().unwrap();
    assert!(width > height && height > 60.);
    assert_eq!(item["transform"]["note_wrap"], true);

    let long = "A line long enough to wrap into several rows on the note. ".repeat(5);
    cli.op("edit", &["--id", id, "--text", &long]);
    let reopened = cli.info();
    let item = &reopened["items"][0];
    assert_eq!(item["bounds"][2], width);
    assert!(item["bounds"][3].as_f64().unwrap() > height);
    assert_eq!(item["content"]["text"], long);
}

#[test]
fn image_marks_survive_reopen_and_can_be_replaced_and_removed() {
    let cli = Native::new();
    cli.op("create", &[]);
    let image = cli.op("add", &[cli.image().to_str().unwrap()]);
    let id = image["results"][0]["id"].as_str().unwrap();
    cli.op("edit", &["--id", id, "--image-mark", "star"]);
    assert_eq!(cli.info()["items"][0]["transform"]["image_mark"], "star");

    let edited = success(cli.agent(&[json!({"ops":[
        {"op":"open","path":cli.board},
        {"op":"edit","id":id,"transform":{"image_mark":"blue"}},
        {"op":"undo"},
        {"op":"info"},
        {"op":"redo"},
        {"op":"save"}
    ]})]));
    assert_eq!(
        edited["results"][3]["items"][0]["transform"]["image_mark"],
        "star"
    );
    assert_eq!(cli.info()["items"][0]["transform"]["image_mark"], "blue");

    cli.op("edit", &["--id", id, "--image-mark", "none"]);
    assert_eq!(cli.info()["items"][0]["transform"]["image_mark"], "none");
}

#[test]
fn drawing_layer_survives_reopen_and_keeps_standalone_strokes_separate() {
    let cli = Native::new();
    cli.op("create", &[]);
    let mut args = vec!["--point", "0,0", "--point", "10,10"];
    let loose = cli.op("stroke", &args);
    assert!(loose["results"][0]["item"]["parent"].is_null());
    args.push("--drawing-layer");
    let pen = cli.op("stroke", &args);
    let parent = &pen["results"][0]["item"]["parent"];
    assert!(parent.is_string());
    args.extend(["--style", "marker"]);
    let marker = cli.op("stroke", &args);
    assert_eq!(&marker["results"][0]["item"]["parent"], parent);
    for mode in ["horizontal", "vertical", "grid", "optimal"] {
        cli.op("arrange", &["--mode", mode, "--gap", "12"]);
        let info = cli.info();
        let items = info["items"].as_array().unwrap();
        assert_eq!(items.len(), 4);
        let strokes: Vec<_> = items
            .iter()
            .filter(|item| &item["parent"] == parent)
            .collect();
        assert_eq!(strokes.len(), 2);
        // Same path, different widths. The two centers must stay coincident.
        assert_eq!(strokes[0]["center"], strokes[1]["center"]);
    }
}

#[test]
fn annotation_commands_persist_strokes_and_reflow_scaled_cards() {
    let cli = Native::new();
    cli.op("create", &[]);
    let note = cli.op("note", &["# Costume study\n- [ ] Add warm light"]);
    let note = &note["results"][0]["item"];
    let width = note["rect"][2].as_f64().unwrap();
    let height = note["rect"][3].as_f64().unwrap();
    let id = note["id"].as_str().unwrap();
    cli.op("edit", &["--id", id, "--note-font-size", "48"]);
    let stroke = cli.op(
        "stroke",
        &[
            "--style", "arrow", "--point", "0,0", "--point", "30,60", "--color", "0x159954",
        ],
    );
    let stroke = &stroke["results"][0]["item"];
    assert_eq!(stroke["kind"], "stroke");
    assert_eq!(stroke["content"]["color"], json!([21, 153, 84]));
    let reopened = cli.info();
    let items = reopened["items"].as_array().unwrap();
    let reflowed = items.iter().find(|item| item["id"] == id).unwrap();
    assert_eq!(reflowed["transform"]["note_markup"], true);
    assert_eq!(reflowed["rect"][2], width);
    assert!(reflowed["rect"][3].as_f64().unwrap() > height * 1.8);
    assert_eq!(
        items
            .iter()
            .find(|item| item["id"] == stroke["id"])
            .unwrap(),
        stroke
    );
}

#[test]
fn shape_commands_store_outlines_from_opposite_corners() {
    let cli = Native::new();
    cli.op("create", &[]);
    for style in ["line", "rectangle", "ellipse"] {
        let result = cli.op(
            "stroke",
            &[
                "--style", style, "--point", "90,60", "--point", "10,20", "--width", "4",
            ],
        );
        let item = &result["results"][0]["item"];
        let points = item["content"]["points"].as_array().unwrap();
        assert_eq!(points.first() == points.last(), style != "line");
        match style {
            "line" => assert_eq!(points.len(), 2),
            "rectangle" => assert!(points.len() > 5),
            _ => assert!(points.len() >= 129),
        }
        assert!(cli.info()["items"].as_array().unwrap().contains(item));
    }
}

#[test]
fn connector_cli_preserves_links_when_boards_are_reopened() {
    let cli = Native::new();
    cli.op("create", &[]);
    let from = cli.op("note", &["First", "--at", "0,0"]);
    let to = cli.op("note", &["Second", "--at", "700,0"]);
    let from = from["results"][0]["id"].as_str().unwrap();
    let to = to["results"][0]["id"].as_str().unwrap();
    let stroke = cli.op("stroke", &["--style", "arrow", "--from", from, "--to", to]);
    let stroke = &stroke["results"][0]["item"];
    assert_eq!(stroke["content"]["targets"], json!([from, to]));

    cli.op("move", &["--id", to, "--delta", "0,300"]);
    let info = cli.info();
    let arrow = info["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == stroke["id"])
        .unwrap();
    assert_eq!(arrow["content"]["targets"], json!([from, to]));
    assert!(arrow["rect"][3].as_f64().unwrap() > stroke["rect"][3].as_f64().unwrap());
}

#[test]
fn coordinate_limit_errors_leave_saved_bytes_unchanged() {
    let cli = Native::new();
    cli.op("create", &[]);
    cli.op("note", &["limit", "--at", "1000000000,0"]);
    let before = fs::read(&cli.board).unwrap();
    let error = failure(cli.invoke(&["note", cli.board.to_str().unwrap(), "too far"]));
    assert!(error["error"].as_str().unwrap().contains("rectangle"));
    assert_eq!(fs::read(&cli.board).unwrap(), before);
}

#[test]
fn saving_in_place_or_elsewhere_leaves_no_recovered_tail() {
    let cli = Native::new();
    // An older fixture would be compacted during migration instead of appending.
    let fixture = format!("moth/v{}.moth", moth_format::board::SCHEMA);
    fs::copy(corpus(&fixture), &cli.board).unwrap();
    fs::OpenOptions::new()
        .append(true)
        .open(&cli.board)
        .unwrap()
        .write_all(b"interrupted checkpoint")
        .unwrap();
    let output =
        cli.agent(&[json!({"ops":[{"op":"open","path":cli.board},{"op":"save"},{"op":"info"}]})]);
    let reply = success(output);
    assert_eq!(reply["results"][2]["recovered"], true);
    // The save writes its checkpoint back over the torn bytes and cuts them off.
    assert_eq!(
        success(cli.invoke(&["check", cli.board.to_str().unwrap()]))["results"][0]["valid"],
        true
    );
    fs::OpenOptions::new()
        .append(true)
        .open(&cli.board)
        .unwrap()
        .write_all(b"interrupted checkpoint")
        .unwrap();
    failure(cli.invoke(&["check", cli.board.to_str().unwrap()]));
    let clean = cli.root.join("clean.moth");
    let output = cli.agent(&[
        json!({"ops":[{"op":"open","path":cli.board},{"op":"save","path":clean},{"op":"check"}]}),
    ]);
    let reply = success(output);
    assert_eq!(reply["results"][2]["valid"], true);
    assert_eq!(
        success(cli.invoke(&["check", clean.to_str().unwrap()]))["results"][0]["valid"],
        true
    );
}

#[test]
fn stored_origins_drive_manual_and_automatic_groups() {
    let cli = Native::new();
    success(cli.invoke(&["create", cli.board.to_str().unwrap()]));
    let a = cli.root.join("one").join("refs");
    let b = cli.root.join("two").join("refs");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::copy(cli.image(), a.join("first.png")).unwrap();
    fs::copy(cli.image(), a.join("second.png")).unwrap();
    fs::copy(cli.image(), b.join("third.png")).unwrap();
    let first = cli.op(
        "add",
        &[a.join("first.png").to_str().unwrap(), "--at", "13,-27"],
    )["results"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    cli.op("add", &[b.join("third.png").to_str().unwrap()]);
    cli.op("group-origin", &[]);
    let before = cli.info();
    let first_group = before["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == first)
        .unwrap()["parent"]
        .clone();
    assert!(first_group.is_string());
    let second = cli.op(
        "add",
        &[a.join("second.png").to_str().unwrap(), "--group-origin"],
    );
    assert_eq!(second["results"][0]["item"]["parent"], first_group);
    let after = cli.info();
    let groups: Vec<_> = after["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "group")
        .collect();
    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|g| g["content"]["title"] == "refs"));
    assert_ne!(groups[0]["origin"], groups[1]["origin"]);
    cli.op("group-origin", &[]);
    assert_eq!(cli.info()["items"], after["items"]);
}

#[test]
fn native_point_snapping_moves_both_axes_and_preserves_relative_positions() {
    let cli = Native::new();
    success(cli.invoke(&["create", cli.board.to_str().unwrap()]));
    let first = cli.op("note", &["first", "--at", "137,-73"])["results"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let second = cli.op("note", &["second", "--at", "177,-33"])["results"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    cli.op("snap-grid", &["--id", &first, &second, "--step", "100"]);
    let info = cli.info();
    let items = info["items"].as_array().unwrap();
    let a = &items.iter().find(|i| i["id"] == first).unwrap()["rect"];
    let b = &items.iter().find(|i| i["id"] == second).unwrap()["rect"];
    assert_eq!(a[0], 100.);
    assert_eq!(a[1], -100.);
    assert_eq!(b[0], 140.);
    assert_eq!(b[1], -60.);
    let rejected = cli
        .command()
        .arg("--json")
        .arg("snap-grid")
        .arg(&cli.board)
        .args(["--step", "0"])
        .output()
        .unwrap();
    assert!(!rejected.status.success());
}

#[test]
fn native_frame_edge_moves_selected_items_as_a_block() {
    let cli = Native::new();
    success(cli.invoke(&["create", cli.board.to_str().unwrap()]));
    let first = cli.op("note", &["first", "--at", "137,-73"])["results"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let second = cli.op("note", &["second", "--at", "177,-33"])["results"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    cli.op(
        "move-to-frame-edge",
        &[
            "--edge",
            "left",
            "--frame",
            "-100,-100,500,400",
            "--id",
            &first,
            &second,
        ],
    );
    let info = cli.info();
    let items = info["items"].as_array().unwrap();
    for (id, x, y) in [(first, -100., -73.), (second, -60., -33.)] {
        let rect = &items.iter().find(|i| i["id"] == id).unwrap()["rect"];
        assert_eq!(rect[0], x);
        assert_eq!(rect[1], y);
    }
    let rejected = cli
        .command()
        .arg("--json")
        .arg("move-to-frame-edge")
        .arg(&cli.board)
        .args(["--edge", "left", "--frame", "0,0,0,400"])
        .output()
        .unwrap();
    assert!(!rejected.status.success());
}

#[test]
fn native_gif_frame_exports_png_and_adds_an_independent_still() {
    let cli = Native::new();
    success(cli.invoke(&["create", cli.board.to_str().unwrap()]));
    let source = cli.root.join("motion.gif");
    fs::write(
        &source,
        include_bytes!("../../moth-io/tests/fixtures/animated.gif"),
    )
    .unwrap();
    let gif = cli.op("add", &[source.to_str().unwrap()]);
    let id = gif["results"][0]["id"].as_str().unwrap();
    let info = cli.op("gif-info", &["--id", id]);
    assert_eq!(info["results"][0]["delays_ms"], json!([20, 70, 110, 100]));
    cli.op("edit", &["--id", id, "--sampling", "2"]);
    assert_eq!(cli.info()["items"][0]["transform"]["sampling"], 2);

    let exported = cli.root.join("frame.png");
    cli.op(
        "gif-frame",
        &["--id", id, "--frame", "3", exported.to_str().unwrap()],
    );
    let png = fs::read(&exported).unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    let still = cli.op("gif-frame", &["--id", id, "--frame", "3", "--at", "90,40"]);
    let still = &still["results"][0];
    assert_eq!(still["item"]["rect"], json!([90.0, 40.0, 3.0, 1.0]));
    assert_ne!(still["id"].as_str().unwrap(), id);
    assert_eq!(cli.info()["items"].as_array().unwrap().len(), 2);
    // The original is still animated after saving and reopening the board.
    assert_eq!(cli.op("gif-info", &["--id", id])["results"][0]["frames"], 4);
}

#[test]
fn find_and_tag_use_local_data_without_editing_the_board() {
    let cli = Native::new();
    cli.op("create", &[]);
    let image = cli.image();
    let result = cli.op("add", &[image.to_str().unwrap()]);
    let id = result["results"][0]["item"]["id"].as_str().unwrap();
    cli.op("note", &["Вечерний свет"]);
    let original = fs::read(&cli.board).unwrap();
    cli.op("tag", &["--id", id, "--tags", " Light, свет, LIGHT "]);
    let hits = cli.op("find", &["--tag", "СВЕТ"]);
    assert_eq!(hits["results"][0]["items"][0]["id"], id);
    assert_eq!(hits["results"][0]["items"][0]["tags"], "Light, свет");
    assert_eq!(
        cli.op("find", &["--query", "вечер"])["results"][0]["total"],
        1
    );
    assert_eq!(
        cli.op("find", &["--tag", "light", "--mark", "star"])["results"][0]["total"],
        0
    );
    cli.op("tag", &["--id", id, "--tags", ""]);
    assert_eq!(
        cli.op("find", &["--tag", "light"])["results"][0]["total"],
        0
    );
    assert_eq!(fs::read(&cli.board).unwrap(), original);
}
