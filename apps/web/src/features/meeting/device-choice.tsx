import { useEffect, useId, useState } from 'react'
import { SelectField } from '@/shared/components/field'
import type { Visit } from './visit'

const KINDS = [
  { kind: 'camera', source: 'videoinput', label: '摄像头' },
  { kind: 'microphone', source: 'audioinput', label: '麦克风' },
  { kind: 'speaker', source: 'audiooutput', label: '扬声器' },
] as const

/** Browsers name devices only after one of their kind was opened, so `opened` reads them again. */
function useDevices(opened: string) {
  const [devices, setDevices] = useState<MediaDeviceInfo[]>([])
  // biome-ignore lint/correctness/useExhaustiveDependencies: see above
  useEffect(() => {
    let isGone = false
    const read = () =>
      navigator.mediaDevices.enumerateDevices().then(
        (found) => {
          if (!isGone) setDevices(found)
        },
        () => {},
      )
    void read()
    navigator.mediaDevices.addEventListener('devicechange', read)
    return () => {
      isGone = true
      navigator.mediaDevices.removeEventListener('devicechange', read)
    }
  }, [opened])
  return devices
}

/** Chooses camera, microphone and, where the browser can, loudspeaker. */
export function DeviceChoice({ visit }: { visit: Visit }) {
  const id = useId()
  const { camera, microphone } = visit.devices
  const used = {
    camera: camera.deviceId,
    microphone: microphone.deviceId,
    speaker: visit.chosen.speaker ?? 'default',
  }
  const devices = useDevices(`${camera.deviceId} ${microphone.deviceId}`)
  return (
    <div className="space-y-4">
      {KINDS.map(({ kind, source, label }) => {
        if (kind === 'speaker' && !('setSinkId' in HTMLMediaElement.prototype))
          return null
        const found = devices.filter(
          (device) => device.kind === source && device.deviceId && device.label,
        )
        if (found.length === 0) return null
        const value = found.some(({ deviceId }) => deviceId === used[kind])
          ? used[kind]!
          : found[0]!.deviceId
        return (
          <SelectField
            key={kind}
            id={`${id}-${kind}`}
            label={label}
            options={Object.fromEntries(
              found.map(({ deviceId, label }) => [deviceId, label]),
            )}
            value={value}
            onChange={(deviceId) => visit.choose(kind, deviceId)}
            isDisabled={visit.isOpening}
          />
        )
      })}
    </div>
  )
}
