import { Check, FileVideo, Folder, HardDrive, Network } from "lucide-react"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select"
import { Spinner } from "@/components/ui/spinner"

export const boards = { zero2w: "Zero 2 W", pi4: "Pi 4 Model B" }

const filename = (path) => path?.split("/").at(-1)

function clipDetails(clip) {
  return `${clip.width} × ${clip.height} · ${clip.fps} fps · ${clip.frames.toLocaleString()} frames`
}

export function PlayersStep({ players, updateCount, updatePlayer, chooseVideo }) {
  const firstClip = players[0].clip
  const matched = firstClip && players.every(({ clip }) => clip?.frames === firstClip.frames)
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <Label htmlFor="player-count">Number of players</Label>
          <NativeSelect id="player-count" value={players.length} onChange={(event) => updateCount(Number(event.target.value))}>
            {Array.from({ length: 16 }, (_, index) => <NativeSelectOption key={index} value={index + 1}>{index + 1}</NativeSelectOption>)}
          </NativeSelect>
        </div>
        {matched && <Badge variant="secondary" role="status"><Check /> {firstClip.frames.toLocaleString()}{players.length > 1 ? " matching" : ""} frames at {firstClip.fps} fps</Badge>}
      </div>
      <div className="space-y-3">
        {players.map((player, index) => (
          <Card key={player.id} className="gap-3 py-4 shadow-none">
            <CardHeader className="px-4">
              <CardTitle className="text-sm">Player {index + 1}</CardTitle>
            </CardHeader>
            <CardContent className="space-y-2 px-4">
              <div className="grid grid-cols-2 gap-3 min-[790px]:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(0,1.35fr)]">
                <div className="grid gap-2">
                  <Label htmlFor={`name-${player.id}`}>Name</Label>
                  <Input id={`name-${player.id}`} autoComplete="off" spellCheck={false} maxLength={50} required
                    value={player.name} onChange={(event) => updatePlayer(player.id, { name: event.target.value })} />
                </div>
                <div className="grid gap-2 [&>div]:w-full">
                  <Label htmlFor={`board-${player.id}`}>Pi model</Label>
                  <NativeSelect id={`board-${player.id}`} className="w-full"
                    value={player.board} onChange={(event) => updatePlayer(player.id, { board: event.target.value })}>
                    {Object.entries(boards).map(([board, label]) => <NativeSelectOption key={board} value={board}>{label}</NativeSelectOption>)}
                  </NativeSelect>
                </div>
                <div className="col-span-2 grid min-w-0 gap-2 min-[790px]:col-span-1">
                  <Label htmlFor={`video-${player.id}`}>Video</Label>
                  <Button type="button" variant="outline" id={`video-${player.id}`} className="min-w-0 justify-start"
                    title={player.video} disabled={player.checking}
                    aria-label={`Choose video for player ${index + 1}${player.video ? `, selected ${filename(player.video)}` : ""}`}
                    onClick={() => chooseVideo(player)}>
                    {player.checking ? <Spinner aria-hidden="true" /> : <FileVideo aria-hidden="true" />}
                    <span className="truncate">{filename(player.video) ?? "Choose video…"}</span>
                  </Button>
                </div>
              </div>
              <p className={`text-xs wrap-anywhere ${player.error ? "text-destructive" : "text-muted-foreground"}`} role="status">
                {player.checking ? "Checking every frame…" : player.error || (player.clip && clipDetails(player.clip))}
              </p>
            </CardContent>
          </Card>
        ))}
      </div>
    </div>
  )
}

export function NetworkStep({ mode, setConnection, wifi, changeWifi }) {
  return (
    <Card className="shadow-none">
      <CardContent className="space-y-5">
        <div className="grid gap-2">
          <Label htmlFor="connection">Connection type</Label>
          <NativeSelect id="connection" value={mode} onChange={(event) => setConnection(event.target.value)}>
            <NativeSelectOption value="wifi">Wi-Fi</NativeSelectOption>
            <NativeSelectOption value="ethernet">Ethernet</NativeSelectOption>
          </NativeSelect>
        </div>
        {mode === "ethernet" ? (
          <p className="text-sm text-muted-foreground">
            Connect each Pi to the same local network with DHCP. Zero 2 W players need a USB Ethernet adapter.
          </p>
        ) : (
          <>
            <p className="text-sm text-muted-foreground">Use the same 2.4 GHz WPA2 Personal network for every player.</p>
            <div className="grid gap-4 min-[790px]:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_6rem]">
              <div className="grid gap-2">
                <Label htmlFor="ssid">Network name</Label>
                <Input id="ssid" placeholder="Wi-Fi SSID" autoComplete="off" required value={wifi.ssid}
                  onChange={(event) => changeWifi({ ssid: event.target.value })} />
              </div>
              <div className="grid gap-2">
                <Label htmlFor="password">Password</Label>
                <Input id="password" type="password" autoComplete="off" required value={wifi.password}
                  onChange={(event) => changeWifi({ password: event.target.value })} />
              </div>
              <div className="grid gap-2">
                <Label htmlFor="country">Country</Label>
                <Input id="country" placeholder="e.g. AU" autoComplete="off" maxLength={2} required value={wifi.country}
                  onChange={(event) => changeWifi({ country: event.target.value.toUpperCase() })} />
              </div>
            </div>
            <div className="flex items-center gap-2">
              <Checkbox id="hidden-network" checked={wifi.hidden} onCheckedChange={(hidden) => changeWifi({ hidden })} />
              <Label htmlFor="hidden-network">Hidden network</Label>
            </div>
          </>
        )}
      </CardContent>
    </Card>
  )
}

function FileRow({ label, path, icon: Icon, action, onChoose }) {
  return (
    <div className="grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-3 px-4 py-3">
      <span className="grid size-8 place-items-center rounded-md bg-muted text-muted-foreground">
        <Icon className="size-4" aria-hidden="true" />
      </span>
      <div className="min-w-0">
        <p className="text-sm font-medium">{label}</p>
        <p className="truncate text-xs text-muted-foreground" title={path}>{path || (Icon === Folder ? "No folder selected" : "No image selected")}</p>
      </div>
      <Button type="button" variant="outline" size="sm" aria-label={`Choose ${label.toLowerCase()}`} onClick={onChoose}>{action}</Button>
    </div>
  )
}

export function FilesStep({ requiredBoards, baseImages, destination, chooseBase, chooseDestination }) {
  return (
    <Card className="gap-0 divide-y py-0 shadow-none">
      {requiredBoards.map((board) => (
        <FileRow key={board} label={`${boards[board]} base image`} path={baseImages[board]}
          icon={HardDrive} action="Choose image…" onChoose={() => chooseBase(board)} />
      ))}
      <FileRow label="Export folder" path={destination} icon={Folder} action="Choose folder…" onChoose={chooseDestination} />
    </Card>
  )
}

export function ReviewStep({ players, mode, wifi, requiredBoards, baseImages, destination, result }) {
  if (result) {
    return (
      <Card className="shadow-none">
        <CardHeader>
          <CardTitle>Exported images</CardTitle>
          <p className="text-sm wrap-anywhere text-muted-foreground">{result.directory}</p>
        </CardHeader>
        <CardContent className="space-y-4">
          <ul className="divide-y">
            {result.images.map((image) => (
              <li key={image.filename} className="py-2 text-sm wrap-anywhere">
                <p className="font-medium">{image.filename}</p>
                <p className="text-muted-foreground">
                  {boards[image.board]}{image.hostname && ` · ${image.hostname}`} · {(image.bytes / 1024 ** 2).toLocaleString(undefined, { maximumFractionDigits: 1 })} MiB
                </p>
              </li>
            ))}
          </ul>
          <p className="text-sm text-muted-foreground">
            Flash each image to a separate card.{mode === "wifi" && " The exported images contain the Wi-Fi access key."}
          </p>
        </CardContent>
      </Card>
    )
  }
  return (
    <div className="grid gap-3">
      <Card className="gap-3 py-4 shadow-none">
        <CardHeader className="px-4"><CardTitle className="text-sm">Players</CardTitle></CardHeader>
        <CardContent className="px-4">
          <ul className="divide-y">
            {players.map(({ id, name, board, video, clip }) => (
              <li key={id} className="flex flex-wrap items-center justify-between gap-x-4 py-2 text-sm">
                <span className="font-medium">{name} <span className="font-normal text-muted-foreground">· {boards[board]}</span></span>
                <span className="max-w-full truncate text-muted-foreground" title={video}>{filename(video)} · {clip && clipDetails(clip)}</span>
              </li>
            ))}
          </ul>
        </CardContent>
      </Card>
      <Card className="gap-2 py-4 shadow-none">
        <CardHeader className="px-4"><CardTitle className="flex items-center gap-2 text-sm"><Network aria-hidden="true" className="size-4" /> Network</CardTitle></CardHeader>
        <CardContent className="px-4 text-sm wrap-anywhere text-muted-foreground">
          {mode === "offline" ? "Offline playback" : mode === "ethernet" ? "Ethernet · DHCP"
            : `Wi-Fi · ${wifi.ssid} · ${wifi.country}${wifi.hidden ? " · Hidden network" : ""}`}
        </CardContent>
      </Card>
      <Card className="gap-3 py-4 shadow-none">
        <CardHeader className="px-4"><CardTitle className="text-sm">Image files</CardTitle></CardHeader>
        <CardContent className="px-4">
          <dl className="space-y-2 text-sm">
            {requiredBoards.map((board) => (
              <div key={board}>
                <dt className="font-medium">{boards[board]} base image</dt>
                <dd className="wrap-anywhere text-muted-foreground">{baseImages[board]}</dd>
              </div>
            ))}
            <div>
              <dt className="font-medium">Export folder</dt>
              <dd className="wrap-anywhere text-muted-foreground">{destination}</dd>
            </div>
          </dl>
        </CardContent>
      </Card>
    </div>
  )
}
