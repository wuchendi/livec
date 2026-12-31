import { SoundTest } from '@/features/effects/sound-test'
import { Button } from '@/shared/components/ui/button'
import { DeviceChoice } from './device-choice'
import { OwnControls, OwnNotices, OwnPicture } from './own-controls'
import type { Visit } from './visit'

interface Props {
  visit: Visit
  onJoin: () => void
}

/** Before joining: the own picture and sound, which nobody else gets yet. */
export function Preparation({ visit, onJoin }: Props) {
  const isJoining = visit.step === 'joining'
  const sound = visit.devices.microphone.outputs?.sound
  return (
    <div className="mx-auto grid max-w-4xl gap-6 pt-4 md:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
      <div className="space-y-3">
        <div className="aspect-video overflow-hidden rounded-lg bg-stage text-stage-foreground">
          <OwnPicture visit={visit} />
        </div>
        <OwnNotices visit={visit} />
        <div className="flex flex-wrap justify-center gap-2">
          <OwnControls visit={visit} />
        </div>
      </div>
      <div className="space-y-6">
        <DeviceChoice visit={visit} />
        {sound && <SoundTest track={sound} speaker={visit.chosen.speaker} />}
        <div className="space-y-2">
          <Button className="w-full" disabled={isJoining} onClick={onJoin}>
            {isJoining ? '正在加入…' : '加入会议'}
          </Button>
          <p className="text-sm text-muted-foreground">
            不打开摄像头和麦克风也可以加入，进入会议后随时可以打开。
          </p>
        </div>
      </div>
    </div>
  )
}
