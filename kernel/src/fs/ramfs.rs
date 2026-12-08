use super::Node;

pub fn populate(root: &mut Node) {
    let mut etc = Node::dir("etc");
    etc.add(Node::file("hostname", b"ozvyx\n"));
    etc.add(Node::file("motd", b"OzvyX OS - zero trust mobile system\n"));
    root.add(etc.system(false));

    let mut home = Node::dir("home");
    home.add(Node::file("readme.txt", b"ramfs is writable: write /home/notes.txt hello\n"));
    home.add(Node::file("notes.txt", b""));
    root.add(home.system(true));

    let mut bin = Node::dir("bin");
    bin.add(Node::file("demo", include_bytes!("../../../build/demo.elf")));
    bin.add(Node::file("crash", include_bytes!("../../../build/crash.elf")));
    bin.add(Node::file("hello", include_bytes!("../../../build/hello.elf")));
    root.add(bin.system(false));
    root.add(Node::dir("tmp").system(true));
    root.add(Node::dir("ozvyx").system(false));
}
