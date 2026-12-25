export class HttpError extends Error {
  constructor(
    readonly status: number,
    /** Tells the reason; empty when something other than the service answered. */
    readonly code: string,
  ) {
    super(`${status} ${code}`)
  }
}

/** Sends a request to the service. Answers without a body give `undefined`. */
export async function http<T = void>(
  method: string,
  path: string,
  body?: unknown,
): Promise<T> {
  const response = await fetch(`/api${path}`, {
    method,
    headers:
      body === undefined ? undefined : { 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  const text = await response.text()
  if (!response.ok) throw new HttpError(response.status, errorCode(text))
  return (text ? JSON.parse(text) : undefined) as T
}

function errorCode(text: string): string {
  try {
    return String(JSON.parse(text).error)
  } catch {
    return ''
  }
}
