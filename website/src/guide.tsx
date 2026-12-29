import React from "react"

export function Screenshot({ name, alt }: { name: string, alt: string }) {
  return <a className="screenshot" href={name + ".png"} aria-label={"Enlarge screenshot of " + alt}>
    <img src={name + ".png"} width="1070" height="800" loading="lazy" alt={alt} />
  </a>
}

export function DashboardGuide() {
  return <>
    <h2 id="dashboard">Control playback from Dashboard</h2>
    <p>Select <strong>Dashboard</strong> at the bottom left and open your saved installation. Connect your Mac to the players’ network. For Private Wi-Fi, use <strong>Join network</strong>. This may disconnect your Mac from its usual Wi-Fi.</p>
    <p>Check each player’s health or open <strong>Details</strong> for diagnostics. Pause, play, restart or mute the group. To jump to a point in the loop, enter minutes and seconds and select <strong>Seek</strong>. Keep the app open until all players confirm the change.</p>
    <Screenshot name="dashboard" alt="Dashboard showing two healthy players and group playback controls" />

    <h2 id="updates">Update players over the network</h2>
    <p>In Dashboard, select <strong>Check for updates</strong> while your Mac has internet access. With all compatible players connected, choose <strong>Stage player app</strong> or <strong>Stage system</strong> and confirm the transfer. Playback continues while the update copies to the players.</p>
    <p>Restart playback for an app update or reboot the players for a system update. To wait until after the show, enter a local time and choose <strong>Schedule…</strong>. Keep the app open and the Mac awake and connected until the update finishes.</p>
    <Screenshot name="updates" alt="A staged player app update with Restart playback and Schedule options" />
    <p>To replace a video, choose <strong>Edit or reflash…</strong> and prepare the affected card again. Network updates change player software only.</p>
  </>
}
