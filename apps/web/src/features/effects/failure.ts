import type { PictureOutput } from './picture'
import type { PictureSettings } from './settings'

/** The background is missing. Nobody else may see this picture unless the user agrees. */
export const showsRoom = (picture: PictureOutput, settings: PictureSettings) =>
  picture.state === 'failed' && settings.background !== 'none'

/** What the user has to know about the picture. */
export function noticeOf(
  picture: PictureOutput,
  settings: PictureSettings,
  isHidden: boolean,
): string | undefined {
  if (isHidden)
    return '背景特效已停止，画面已隐藏，声音仍在继续。请换一个背景，或选“不处理”显示房间'
  if (showsRoom(picture, settings))
    return '背景特效已停止，现在画面里能看到你的房间'
  if (picture.state === 'failed') return '特效已停止，现在是摄像头的原始画面'
  if (picture.state === 'reduced') return '设备速度不够，特效已简化'
}
