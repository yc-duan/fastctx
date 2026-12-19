use std::path::PathBuf;

pub async fn pick(folder: bool) -> Result<Vec<PathBuf>, String> {
    let result = async {
        let files = ashpd::desktop::file_chooser::SelectedFiles::open_file()
            .directory(folder)
            .multiple(!folder)
            .modal(true)
            .send()
            .await?
            .response()?;
        files
            .uris()
            .iter()
            .map(|uri| uri.to_file_path().map_err(|_| ashpd::Error::ParseError("the selection is not a local path")))
            .collect::<Result<Vec<_>, _>>()
    }
    .await;
    match result {
        Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => Ok(Vec::new()),
        result => result.map_err(|error| error.to_string()),
    }
}
