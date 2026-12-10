#[tokio::main]
async fn main() -> anyhow::Result<()> {
    xray_server::run().await
}
