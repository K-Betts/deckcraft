/// The browser-owned connection to the presenter window.
#[derive(Default)]
pub struct Services {
    /// Presenter popup link; absent on native hosts.
    pub presenter: Option<Box<dyn craft::web_host::link::WindowLink>>,
    /// Google Drive, updates and the handwriting store (the maths edition's).
    pub maths: crate::maths::app::MathsServices,
}
