import { useEffect, useState } from 'react'
import { explain } from '@/shared/lib/explain'
import type { Chosen } from './devices'
import { CAMERA_ENDED, isPhone, openDevices } from './devices'
import type { Outputs } from './start-effects'
import { startEffects } from './start-effects'

/** Opens camera and microphone with effects while needed. */
export function useOwnOutputs(isNeeded: boolean, chosen: Chosen = {}) {
  const { camera: cameraId, microphone: microphoneId } = chosen
  const [outputs, setOutputs] = useState<Outputs>()
  const [error, setError] = useState('')
  const [isAway, setIsAway] = useState(false)
  const isActive = isNeeded && !isAway

  useEffect(() => {
    if (!isActive) return
    const session = new AbortController()
    const { signal } = session
    const stop = (text: string) => {
      if (signal.aborted) return
      session.abort()
      setOutputs(undefined)
      setError(text)
    }
    const start = async () => {
      const devices = await openDevices('user', {
        camera: cameraId,
        microphone: microphoneId,
      })
      const { camera, microphone } = devices
      const release = () => {
        camera.stop()
        microphone?.stop()
      }
      // Closed while the browser asked for permission
      if (signal.aborted) return release()
      signal.addEventListener('abort', release)
      camera.addEventListener('ended', () => stop(CAMERA_ENDED))
      const effects = await startEffects(
        devices,
        signal,
        // Nobody else sees this picture
        (proceed) => proceed(),
        setOutputs,
      )
      setOutputs(effects.outputs)
    }
    start().catch((error) => stop(explain(error)))
    return () => {
      session.abort()
      setOutputs(undefined)
      setError('')
    }
  }, [isActive, cameraId, microphoneId])

  // Phones stop the camera in the background. Not while the browser still asks for permission
  const isOpen = outputs !== undefined
  useEffect(() => {
    if (!isPhone()) return
    const onChange = () => {
      if (!document.hidden) setIsAway(false)
      else if (isOpen) setIsAway(true)
    }
    document.addEventListener('visibilitychange', onChange)
    return () => document.removeEventListener('visibilitychange', onChange)
  }, [isOpen])

  return { outputs, error }
}
