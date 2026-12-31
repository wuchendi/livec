import type { Participant, Room } from 'livekit-client'
import {
  MicIcon,
  MicOffIcon,
  VideoIcon,
  VideoOffIcon,
  Volume2Icon,
} from 'lucide-react'
import type { ReactNode } from 'react'
import { Consent } from '@/features/effects/consent'
import { EffectsDialog } from '@/features/effects/effects-dialog'
import { Media } from '@/features/realtime/media'
import type { OwnDevices } from '@/features/realtime/own-device'
import { Button } from '@/shared/components/ui/button'
import { cn } from '@/shared/lib/utils'

/** Identity that the service gives the streamer. */
const HOST = 'host'

interface Props {
  room: Room
  devices: OwnDevices
  /** Controls after those for the own devices. */
  children?: ReactNode
}

/** Shows everyone on stage and controls the own microphone and camera. */
export function StageView({ room, devices, children }: Props) {
  const { camera, microphone } = devices
  const me = room.localParticipant
  const people = [me, ...room.remoteParticipants.values()]
  return (
    <div className="space-y-3">
      <ul
        aria-label="台上的人"
        className={cn('grid gap-2', people.length > 1 && 'sm:grid-cols-2')}
      >
        {people.map((person) => (
          <Tile key={person.identity} person={person} isMe={person === me} />
        ))}
      </ul>
      {camera.outputs?.notice && (
        <p role="status" className="text-sm text-destructive">
          {camera.outputs.notice}
        </p>
      )}
      {camera.proceed && <Consent onProceed={camera.proceed} />}
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="outline" size="sm" onClick={microphone.toggle}>
          {microphone.isOn ? <MicIcon /> : <MicOffIcon />}
          {microphone.isOn ? '关闭麦克风' : '打开麦克风'}
        </Button>
        <Button variant="outline" size="sm" onClick={camera.toggle}>
          {camera.isOn ? <VideoIcon /> : <VideoOffIcon />}
          {camera.isOn ? '关闭摄像头' : '打开摄像头'}
        </Button>
        {/* With the camera off, it opens the devices itself, so that effects can be chosen before anybody sees them */}
        <EffectsDialog
          outputs={
            camera.outputs && { ...camera.outputs, ...microphone.outputs }
          }
          isDisabled={camera.isOn && !camera.outputs}
        />
        {camera.isOn && !camera.outputs && !camera.proceed && (
          <span role="status" className="text-sm text-muted-foreground">
            正在打开摄像头…
          </span>
        )}
        {!room.canPlaybackAudio && (
          <Button size="sm" onClick={() => room.startAudio()}>
            <Volume2Icon />
            打开声音
          </Button>
        )}
        {room.state === 'reconnecting' && (
          <span role="status" className="text-sm text-muted-foreground">
            正在重新连接…
          </span>
        )}
        <div className="ml-auto">{children}</div>
      </div>
    </div>
  )
}

function Tile({ person, isMe }: { person: Participant; isMe: boolean }) {
  const [video] = person.videoTrackPublications.values()
  const [audio] = person.audioTrackPublications.values()
  const name = person.identity === HOST ? '主播' : person.name
  return (
    <li className="relative aspect-video overflow-hidden rounded-lg bg-stage text-stage-foreground">
      {video?.track && !video.isMuted ? (
        <Media
          track={video.track}
          className={cn('object-cover', isMe && '-scale-x-100')}
        />
      ) : (
        <p className="grid size-full place-items-center text-sm">
          摄像头已关闭
        </p>
      )}
      {!isMe && audio?.track && <Media track={audio.track} />}
      <p className="absolute bottom-2 left-2 flex max-w-[calc(100%-1rem)] items-center gap-1 rounded-md bg-stage/70 px-2 py-0.5 text-xs">
        {!person.isMicrophoneEnabled && (
          <MicOffIcon aria-label="已静音" className="size-3 shrink-0" />
        )}
        <span className="truncate">
          {name}
          {isMe && '（我）'}
        </span>
      </p>
    </li>
  )
}
