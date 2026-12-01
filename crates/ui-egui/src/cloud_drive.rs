//! Desktop Google Drive and OneDrive requests. The host owns OAuth and network access; the UI
//! keeps only the text and the current result while a request runs.

use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CloudProvider {
    GoogleDrive,
    OneDrive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudFile {
    pub provider: CloudProvider,
    pub id: String,
    pub name: String,
    pub mime_type: Option<String>,
}

#[derive(Clone, Debug)]
pub enum CloudDriveAction {
    List(CloudProvider),
    Download(CloudFile),
    OpenLink(String),
}

pub struct CloudDriveRequest {
    pub action: CloudDriveAction,
    pub google_client_id: String,
    pub onedrive_client_id: String,
}

pub enum CloudDriveResponse {
    Files { provider: CloudProvider, files: Vec<CloudFile> },
    Document { name: String, bytes: Vec<u8> },
}

pub type CloudDriveAnswer = Result<CloudDriveResponse, String>;
pub type CloudDriveHook = Box<dyn Fn(CloudDriveRequest) -> Receiver<CloudDriveAnswer>>;

#[derive(Default)]
pub struct State {
    pub link: String,
    pub files: Vec<CloudFile>,
    pub provider: Option<CloudProvider>,
    pub pending: Option<Receiver<CloudDriveAnswer>>,
    pub error: Option<String>,
}

impl State {
    pub fn start(&mut self, hook: Option<&CloudDriveHook>, request: CloudDriveRequest) {
        self.error = None;
        match &request.action {
            CloudDriveAction::List(provider) => {
                self.provider = Some(*provider);
                self.files.clear();
            }
            CloudDriveAction::OpenLink(_) => {
                self.provider = None;
                self.files.clear();
            }
            CloudDriveAction::Download(_) => {}
        }
        self.pending = hook.map(|run| run(request));
        if self.pending.is_none() {
            self.error = Some("Cloud files aren't available in this build.".into());
        }
    }

    pub fn poll(&mut self) -> Option<CloudDriveAnswer> {
        let rx = self.pending.as_ref()?;
        let result = match rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("The cloud request stopped before it finished.".into())),
        }?;
        self.pending = None;
        Some(result)
    }
}
