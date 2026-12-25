import { useSession } from './session'

export class HttpError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message)
  }
}

/** Sends a request to the service, as the operator unless another token is given. Answers without a body give `undefined`. */
export async function http<T = void>(
  method: string,
  path: string,
  body?: unknown,
  token = useSession.getState().token,
): Promise<T> {
  const headers: Record<string, string> = {}
  if (token) headers.Authorization = `Bearer ${token}`
  if (body !== undefined) headers['Content-Type'] = 'application/json'
  const response = await fetch(`/api${path}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  const text = await response.text()
  if (!response.ok) throw new HttpError(response.status, errorText(text))
  return (text ? JSON.parse(text) : undefined) as T
}

function errorText(text: string): string {
  try {
    return String(JSON.parse(text).error)
  } catch {
    return text
  }
}
