import { HttpError } from './http'

/** Texts for the error codes of the service. */
const MESSAGES: Record<string, string> = {
  signed_out: '登录已过期，请重新登录',
  wrong_login: '用户名或密码不正确',
  too_many_passwords: '密码错误次数太多，请 5 分钟后再试',
  banned: '这个账号已被封禁，请联系管理员',
  forbidden: '没有权限',
  room_not_found: '房间不存在或已删除',
  user_not_found: '用户不存在或已删除',
  no_broadcast: '直播已经结束',
  broadcast_active: '房间正在直播，请先结束直播',
  other_broadcast_active: '主播的另一个房间还在直播，请先结束那一场',
  invalid_description: '简介最多 500 个字',
  invalid_name: '名称需要 1 到 100 个字',
  stage_full: '台上最多 4 人，请先让一位嘉宾下台',
  request_gone: '对方已经取消申请或下台',
  no_microphone: '对方没有打开麦克风',
  too_many_requests: '申请的人太多了，请稍后再试',
  stage_unavailable: '连麦服务暂时不可用，请稍后再试',
  invalid_message: '消息需要 1 到 200 个字',
  too_many_messages: '发得太快了，请稍等几秒',
  chat_pause: '房间开了慢速模式，请过一会儿再发',
  muted: '你在这个房间被禁言了',
  message_gone: '这条消息已经删除了',
  own_account: '不能封禁、删除自己，也不能修改自己的身份',
  username_taken: '这个用户名已经有人用了',
  invalid_username: '用户名需要 1 到 32 个字，只能用文字、数字和 . _ -',
  password_length: '密码需要 10 到 100 个字符',
  password_common: '这个密码太常见，容易被猜到，请换一个',
  wrong_password: '当前密码不正确',
}

const DEVICE_ERRORS: Record<string, string> = {
  NotAllowedError: '没有获得摄像头、麦克风或屏幕的使用权限',
  NotFoundError: '没有找到摄像头或麦克风',
  NotReadableError: '摄像头或麦克风正被其他程序占用',
}

/** Turns any failure into a text for the user. */
export function explain(error: unknown): string {
  if (error instanceof HttpError)
    return MESSAGES[error.code] ?? '服务暂时不可用，请稍后再试'
  if (error instanceof DOMException && DEVICE_ERRORS[error.name])
    return DEVICE_ERRORS[error.name]!
  return '连接失败，请检查网络后再试'
}
