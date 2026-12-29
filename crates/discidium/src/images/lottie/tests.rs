use super::*;

const SPINNER: &str = r#"{"v":"5.5.0","fr":30,"ip":0,"op":60,"w":100,"h":100,"layers":[
    {"ty":4,"ip":0,"op":60,"st":0,"ks":{"o":{"a":0,"k":100},"r":{"a":1,"k":[
        {"t":0,"s":[0],"i":{"x":[1],"y":[1]},"o":{"x":[0],"y":[0]}},{"t":60,"s":[360]}]},
        "p":{"a":0,"k":[50,50]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]}},
     "shapes":[{"ty":"gr","it":[
        {"ty":"rc","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[40,20]},"r":{"a":0,"k":0}},
        {"ty":"fl","c":{"a":0,"k":[1,0,0,1]},"o":{"a":0,"k":100}},
        {"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},
         "r":{"a":0,"k":0},"o":{"a":0,"k":100}}]}]}]}"#;

#[test]
fn an_animated_sticker_plays_only_while_it_is_shown() {
    let mut animations = Animations::new(Arc::new(|| {}));
    animations.load("a.json".to_owned(), SPINNER.as_bytes().into());
    animations.load("b.json".to_owned(), b"not an animation".as_slice().into());
    for name in ["a.json", "b.json"] {
        let _ = animations.loaded.get(name).unwrap().0.wait();
    }
    assert!(animations.get("a.json").unwrap().is_looping());
    assert!(animations.get("b.json").is_none());
    assert!(!animations.step());
    animations.play("a.json", true);
    assert!(animations.step());
    animations.play("a.json", false);
    assert!(!animations.step());
}
