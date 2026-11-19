fn main() {
    slint_build::compile("ui/main.slint").expect("failed to compile ui/main.slint");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.compile().expect("failed to embed the app icon");
    }
}
