import { execFileSync } from "node:child_process"
import { copyFileSync, existsSync, rmSync } from "node:fs"

// Static hosts with file size limits can serve the DMG from object storage.
export function installerDownload() {
  const filename = "interlupe.dmg"
  const output = `dist/${filename}`
  rmSync(output, { force: true })
  if (process.env.INSTALLER_URL) {
    const url = new URL(process.env.INSTALLER_URL)
    if (url.protocol !== "https:") throw new Error("INSTALLER_URL must use HTTPS")
    return url.href
  }
  const image = "../installer/target/release/notarized/interlupe.dmg"
  if (process.platform === "darwin" && existsSync(image)) {
    execFileSync("codesign", ["--verify", "--strict", image])
    execFileSync("xcrun", ["stapler", "validate", image])
    copyFileSync(image, output)
    return filename
  }
  throw new Error("Set INSTALLER_URL to the hosted DMG or build the notarised disk image first.")
}
