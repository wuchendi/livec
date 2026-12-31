import { expect, it } from 'vitest'
import { explain, explainCode } from './explain'
import { HttpError } from './http'

it.each([
  [new HttpError(409, 'broadcast_active'), '房间正在直播，请先结束直播'],
  [
    new HttpError(409, 'other_broadcast_active'),
    '主播的另一个房间还在直播，请先结束那一场',
  ],
  [new HttpError(401, 'signed_out'), '登录已过期，请重新登录'],
  [new HttpError(413, ''), '文件太大了，请换一个小一点的'],
  [new HttpError(502, 'Service unavailable'), '服务暂时不可用，请稍后再试'],
  [
    new DOMException('', 'NotAllowedError'),
    '没有获得摄像头、麦克风或屏幕的使用权限',
  ],
  [new TypeError('Failed to fetch'), '连接失败，请检查网络后再试'],
])('explains %s', (error, text) => expect(explain(error)).toBe(text))

it.each([
  'invalid_time',
  'invalid_announcement',
  'invalid_picture',
  'cover_not_found',
  'broadcast_not_found',
  'recording_not_found',
  'clip_not_found',
  'invalid_range',
  'clip_too_short',
  'too_many_clips',
  'clips_waiting',
  'files_waiting',
  'disk_full',
  'mixed_sound',
  'conversion_failed',
  'meetings_unavailable',
  'meeting_not_found',
  'meeting_password',
  'no_meeting_password',
  'wrong_meeting_password',
  'invalid_meeting_password',
  'meeting_locked',
  'meeting_full',
  'meeting_removed',
  'meeting_ended',
  'not_in_meeting',
  'cannot_remove',
  'screen_taken',
])('has a text for %s', (code) =>
  expect(explainCode(code)).not.toBe(explainCode('unknown')),
)
