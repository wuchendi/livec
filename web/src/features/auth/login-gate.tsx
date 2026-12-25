import { useMutation, useQueryClient } from '@tanstack/react-query'
import type { ReactNode } from 'react'
import { Notice } from '@/shared/components/notice'
import { Button } from '@/shared/components/ui/button'
import { Input } from '@/shared/components/ui/input'
import { Label } from '@/shared/components/ui/label'
import { explain } from '@/shared/lib/explain'
import { http } from '@/shared/lib/http'
import { useSession } from '@/shared/lib/session'
import { useMeQuery } from './me'

interface Login {
  username: string
  password: string
}

/** Shows the app only after signing in. */
export function LoginGate({ children }: { children: ReactNode }) {
  const { token, setToken } = useSession()
  const me = useMeQuery()
  const client = useQueryClient()
  const signIn = useMutation({
    mutationFn: (login: Login) =>
      http<{ token: string }>('POST', '/session', login),
    onSuccess: (session) => {
      // Nothing that another user saw may stay
      client.clear()
      setToken(session.token)
    },
  })
  if (token) {
    if (me.data) return children
    return (
      me.error && (
        <Notice title="打不开网站" description={explain(me.error)}>
          <Button variant="outline" onClick={() => me.refetch()}>
            重试
          </Button>
        </Notice>
      )
    )
  }
  return (
    <main className="grid min-h-dvh place-items-center p-6">
      <form
        className="w-full max-w-sm space-y-4"
        onSubmit={(event) => {
          event.preventDefault()
          const data = new FormData(event.currentTarget)
          signIn.mutate({
            username: String(data.get('username')).trim(),
            password: String(data.get('password')),
          })
        }}
      >
        <h1 className="text-center text-xl font-semibold">登录 livec</h1>
        <div className="space-y-2">
          <Label htmlFor="username">用户名</Label>
          <Input
            id="username"
            name="username"
            autoComplete="username"
            required
          />
        </div>
        <div className="space-y-2">
          <Label htmlFor="password">密码</Label>
          <Input
            id="password"
            name="password"
            type="password"
            autoComplete="current-password"
            required
          />
        </div>
        <Button type="submit" className="w-full" disabled={signIn.isPending}>
          {signIn.isPending ? '登录中…' : '登录'}
        </Button>
      </form>
    </main>
  )
}
