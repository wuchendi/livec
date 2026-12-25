import { HttpError } from './http'

const MESSAGES: Record<string, string> = {
  'end the active broadcast first': '请先结束正在进行的直播',
  'the room already has an active broadcast': '这个房间已经在直播了',
  'the room has no active broadcast': '直播已经结束',
  'the room has no active standard broadcast': '直播已经结束，请重新开播',
  'the name must have 1 to 100 characters': '名称需要 1 到 100 个字',
  'the room has no active co-host broadcast': '直播已经结束，请重新开播',
  'the stage is full': '台上最多 4 人，请先让一位嘉宾下台',
  'the request is no longer waiting': '对方已经取消申请',
  'the guest is not on stage': '对方已经不在台上',
  'the guest has no microphone on stage': '对方没有打开麦克风',
  'too many requests are waiting': '申请的人太多了，请稍后再试',
  'the stage server is not available': '连麦服务暂时不可用，请稍后再试',
  'sign in first': '登录已过期，请重新登录',
  'wrong username or password': '用户名或密码不正确',
  'the message must have 1 to 200 characters': '消息需要 1 到 200 个字',
  'you are writing too fast': '发得太快了，请稍等几秒',
  'you are muted in this room': '你在这个房间被禁言了',
  'the message is already deleted': '这条消息已经删除了',
  'too many wrong passwords, try again in 5 minutes':
    '密码错误次数太多，请 5 分钟后再试',
  'this account is banned': '这个账号已被封禁，请联系管理员',
  'you cannot ban yourself': '不能封禁自己',
  'not allowed': '没有权限',
  'user not found': '用户不存在或已删除',
  'the username is taken': '这个用户名已经有人用了',
  'the username must have 1 to 32 letters, digits or ._-':
    '用户名需要 1 到 32 个字，只能用文字、数字和 . _ -',
  'the password must have 8 to 100 characters': '密码需要 8 到 100 个字符',
  'the current password is wrong': '当前密码不正确',
  'you cannot change your own role': '不能修改自己的身份',
  'you cannot delete yourself': '不能删除自己',
  'room not found': '房间不存在或已删除',
}

const DEVICE_ERRORS: Record<string, string> = {
  NotAllowedError: '没有获得摄像头、麦克风或屏幕的使用权限',
  NotFoundError: '没有找到摄像头或麦克风',
  NotReadableError: '摄像头或麦克风正被其他程序占用',
}

/** Turns any failure into a text for the user. */
export function explain(error: unknown): string {
  if (error instanceof HttpError)
    return MESSAGES[error.message] ?? '服务暂时不可用，请稍后再试'
  if (error instanceof DOMException && DEVICE_ERRORS[error.name])
    return DEVICE_ERRORS[error.name]!
  return '连接失败，请检查网络后再试'
}
