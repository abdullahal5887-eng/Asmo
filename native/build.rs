fn main() {
    embed_resource::compile("res/asmo.rc", embed_resource::NONE);
    println!("cargo:rerun-if-changed=res/asmo.rc");
    println!("cargo:rerun-if-changed=res/asmo.manifest");
    println!("cargo:rerun-if-changed=res/asmo.ico");
}
