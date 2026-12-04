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

    root.add(Node::dir("bin").system(false));
    root.add(Node::dir("tmp").system(true));
    root.add(Node::dir("ozvyx").system(false));
}
