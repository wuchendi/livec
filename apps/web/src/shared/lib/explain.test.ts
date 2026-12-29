import { expect, it } from 'vitest'
import { explain } from './explain'
import { HttpError } from './http'

it.each([
  [new HttpError(409, 'broadcast_active'), '房间正在直播，请先结束直播'],
  [
    new HttpError(409, 'other_broadcast_active'),
    '主播的另一个房间还在直播，请先结束那一场',
  ],
  [new HttpError(401, 'signed_out'), '登录已过期，请重新登录'],
  [new HttpError(502, 'Service unavailable'), '服务暂时不可用，请稍后再试'],
  [
    new DOMException('', 'NotAllowedError'),
    '没有获得摄像头、麦克风或屏幕的使用权限',
  ],
  [new TypeError('Failed to fetch'), '连接失败，请检查网络后再试'],
])('explains %s', (error, text) => expect(explain(error)).toBe(text))
