//! The product identity of UtauV (`OpenUtau.csproj` AssemblyName and the URLs of `MainWindow`
//! and `UpdaterViewModel`).

pub const APP_NAME: &str = "UtauV";

const UTAUV_REPO_URL: &str = "https://github.com/emeraldsingers/UtauV";

pub fn wiki_url() -> String {
    format!("{UTAUV_REPO_URL}/wiki")
}

pub fn getting_started_url() -> String {
    format!("{UTAUV_REPO_URL}/wiki/Getting-Started")
}

pub fn issues_url() -> String {
    format!("{UTAUV_REPO_URL}/issues")
}
