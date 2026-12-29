import { execFileSync } from "node:child_process"
import { existsSync, rmSync } from "node:fs"

// Static hosts with file size limits can serve the ZIP from object storage.
export function installerDownload() {
  const filename = "Video-Sync-Installer.zip"
  const output = `dist/${filename}`
  rmSync(output, { force: true })
  if (process.env.INSTALLER_URL) {
    const url = new URL(process.env.INSTALLER_URL)
    if (url.protocol !== "https:") throw new Error("INSTALLER_URL must use HTTPS")
    return url.href
  }
  const bundle = "../installer/target/release/bundle/Video Sync Installer.app"
  if (process.platform === "darwin" && existsSync(bundle)) {
    execFileSync("codesign", ["--verify", "--deep", "--strict", bundle])
    execFileSync("ditto", ["-c", "-k", "--keepParent", "--norsrc", bundle, output])
    return filename
  }
  throw new Error("Set INSTALLER_URL to the hosted ZIP or build the macOS preview bundle first.")
}
