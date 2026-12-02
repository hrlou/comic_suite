fn main() {
    match embed_resource::compile("app.rc", std::iter::empty::<&str>()) {
        embed_resource::CompilationResult::NotAttempted(reason) => {
            println!("cargo:warning=Application resources were not embedded: {reason}");
        }
        result => result
            .manifest_optional()
            .expect("Failed to compile application resources"),
    }
}
