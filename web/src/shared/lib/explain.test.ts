import { expect, it } from 'vitest'
import { explain } from './explain'
import { HttpError } from './http'

it.each([
  [
    new HttpError(409, 'end the active broadcast first'),
    '请先结束正在进行的直播',
  ],
  [new HttpError(401, 'sign in first'), '登录已过期，请重新登录'],
  [new HttpError(502, 'Service unavailable'), '服务暂时不可用，请稍后再试'],
  [
    new DOMException('', 'NotAllowedError'),
    '没有获得摄像头、麦克风或屏幕的使用权限',
  ],
  [new TypeError('Failed to fetch'), '连接失败，请检查网络后再试'],
])('explains %s', (error, text) => expect(explain(error)).toBe(text))
