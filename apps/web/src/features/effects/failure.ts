import type { PictureOutput } from './picture'
import type { PictureSettings } from './settings'

const showsRoom = (picture: PictureOutput, settings: PictureSettings) =>
  picture.state === 'failed' && settings.background !== 'none'

/** Before anybody sees the first picture: only a room that should be hidden needs the consent of the user. */
export const needsConsent = showsRoom

/** After that: the picture that goes on, and what the user has to know about it. */
export function goOn(
  picture: PictureOutput,
  settings: PictureSettings,
): { picture: PictureOutput; notice?: string } {
  if (showsRoom(picture, settings))
    return { picture, notice: '背景特效已停止，现在画面里能看到你的房间' }
  if (picture.state === 'failed')
    return { picture, notice: '特效已停止，现在是摄像头的原始画面' }
  if (picture.state === 'reduced')
    return { picture, notice: '设备速度不够，特效已简化' }
  return { picture }
}
