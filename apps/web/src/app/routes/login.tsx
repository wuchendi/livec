import { createFileRoute } from '@tanstack/react-router'
import { LoginPage } from '@/features/auth/login-page'

interface Search {
  /** Path of the page that needed the sign-in. */
  from?: string
}

/** Only pages of this site, because anybody can make a link with another address. */
const isOwnPage = (path: unknown): path is string =>
  typeof path === 'string' &&
  /^\/(?![/\\])/.test(path) &&
  !path.startsWith('/login')

export const Route = createFileRoute('/login')({
  // Without the key, the router would pass on the refused address
  validateSearch: ({ from }: Record<string, unknown>): Search => ({
    from: isOwnPage(from) ? from : undefined,
  }),
  component: Login,
})

function Login() {
  return <LoginPage from={Route.useSearch().from ?? '/'} />
}
