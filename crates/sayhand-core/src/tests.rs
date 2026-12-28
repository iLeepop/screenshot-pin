use screen_core::{Annotation, Document, Edit, Frame, Rect};

use super::parse;

#[test]
fn maps_reversed_corners_and_crop_offset() {
    let region = Rect {
        left: 10,
        top: 20,
        right: 110,
        bottom: 70,
    };
    let Edit::Add(marks) = parse(
        r#"{"size":[10,5],"actions":[
        {"name":"draw","shape":"box","points":[[9,4],[0,0]]},
        {"name":"label","x":9,"y":4,"text":"位置","color":"red"}]}"#,
        region,
    )
    .unwrap() else {
        panic!("expected batch")
    };
    assert_eq!(
        marks,
        vec![
            Annotation::Rectangle {
                rect: region,
                color: 0x7c5cff
            },
            Annotation::Text {
                at: (109, 69),
                text: "位置".into(),
                color: 0xff453a
            }
        ]
    );
}

#[test]
fn rejects_invalid_or_unsupported_actions() {
    let bounds = Frame::from_rgba(4, &[0; 64]).bounds();
    for json in [
        r#"{"actions":[]}"#,
        r#"{"actions":[{"name":"click","x":0,"y":0}]}"#,
        r#"{"size":[0,4],"actions":[{"name":"label","x":0,"y":0,"text":"a"}]}"#,
        r#"{"actions":[{"name":"draw","shape":"line","points":[[0,0],[4,0]]}]}"#,
        r#"{"actions":[{"name":"label","x":0,"y":0,"text":"a","color":"invalid"}]}"#,
    ] {
        assert!(parse(json, bounds).is_err());
    }
}

#[test]
fn ellipse_and_line_share_history_and_failed_batch_is_atomic() {
    let mut doc = Document::new(Frame::from_rgba(11, &[0; 484]));
    let bounds = doc.original().bounds();
    let edit = parse(
        r#"{"actions":[
        {"name":"draw","shape":"circle","points":[[0,0],[10,10]]},
        {"name":"draw","shape":"line","points":[[0,8],[10,8]],"color":"white"}
    ]}"#,
        bounds,
    )
    .unwrap();
    let raster = |_: &str| Err("no fonts".to_string());
    doc.edit(edit, raster).unwrap();
    let painted = doc.image().pixels().to_vec();
    assert_eq!(painted[5], 0x7c5cff);
    assert_eq!(painted[60], 0);
    assert_eq!(painted[93], 0xffffff);
    let bad = parse(
        r#"{"actions":[
        {"name":"draw","shape":"arrow","points":[[0,0],[10,10]]},
        {"name":"label","x":0,"y":0,"text":"bad"}
    ]}"#,
        bounds,
    )
    .unwrap();
    assert!(doc.edit(bad, raster).is_err());
    assert_eq!(doc.image().pixels(), painted);
    doc.edit(Edit::Undo, raster).unwrap();
    assert_eq!(doc.image().pixels(), doc.original().pixels());
    doc.edit(Edit::Redo, raster).unwrap();
    assert_eq!(doc.image().pixels(), painted);
}
