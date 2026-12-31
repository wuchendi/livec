import { MicIcon, MicOffIcon, VideoIcon, VideoOffIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { useEffect, useRef } from 'react'
import { Consent } from '@/features/effects/consent'
import { EffectsDialog } from '@/features/effects/effects-dialog'
import { Button } from '@/shared/components/ui/button'
import { DeviceChoice } from './device-choice'
import type { Visit } from './visit'

/** Text of a button that phones show only as an icon. */
export const ButtonText = ({ children }: { children: ReactNode }) => (
  <span className="max-md:sr-only">{children}</span>
)

/** Buttons for the own microphone and camera with their effects. */
export function OwnControls({ visit }: { visit: Visit }) {
  const { isOpening, chosen } = visit
  const { camera, microphone } = visit.devices
  return (
    <>
      <Button
        variant="outline"
        disabled={isOpening}
        onClick={microphone.toggle}
      >
        {microphone.isOn ? <MicIcon /> : <MicOffIcon />}
        <ButtonText>{microphone.isOn ? '关闭麦克风' : '打开麦克风'}</ButtonText>
      </Button>
      <Button variant="outline" disabled={isOpening} onClick={camera.toggle}>
        {camera.isOn ? <VideoIcon /> : <VideoOffIcon />}
        <ButtonText>{camera.isOn ? '关闭摄像头' : '打开摄像头'}</ButtonText>
      </Button>
      {/* With the camera off, it opens the devices itself, so that effects can be chosen before anybody sees them */}
      <EffectsDialog
        title="设备与特效"
        isCompact
        outputs={camera.outputs && { ...camera.outputs, ...microphone.outputs }}
        isDisabled={isOpening || (camera.isOn && !camera.outputs)}
        chosen={chosen}
      >
        <DeviceChoice visit={visit} />
      </EffectsDialog>
    </>
  )
}

/** What the person has to know or decide about the own camera. */
export function OwnNotices({ visit }: { visit: Visit }) {
  const { outputs, proceed } = visit.devices.camera
  return (
    <>
      {outputs?.notice && (
        <p role="status" className="text-sm text-destructive">
          {outputs.notice}
        </p>
      )}
      {proceed && <Consent onProceed={proceed} />}
    </>
  )
}

/** The own camera with its effects, mirrored. */
export function OwnPicture({ visit }: { visit: Visit }) {
  const { camera } = visit.devices
  const track = camera.outputs?.picture?.track
  if (!track)
    return (
      <p
        role="status"
        className="grid size-full place-items-center text-center text-sm"
      >
        {visit.isOpening
          ? '正在打开摄像头和麦克风…'
          : camera.isOn && !camera.proceed
            ? '正在打开摄像头…'
            : '摄像头已关闭'}
      </p>
    )
  return <Mirror track={track} />
}

function Mirror({ track }: { track: MediaStreamTrack }) {
  const element = useRef<HTMLVideoElement>(null)
  useEffect(() => {
    element.current!.srcObject = new MediaStream([track])
  }, [track])
  return (
    <video
      ref={element}
      className="size-full -scale-x-100 object-cover"
      autoPlay
      muted
      playsInline
      aria-label="我的画面"
    />
  )
}
