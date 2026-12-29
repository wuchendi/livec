/** Tells browsers apart. Computed every time and never stored, so nobody can edit a stored one. */
export async function getFingerprint(): Promise<string> {
  const { default: fingerprintjs } = await import(
    '@fingerprintjs/fingerprintjs'
  )
  // Without reports to the maker of the library
  const agent = await fingerprintjs.load({ monitoring: false })
  return (await agent.get()).visitorId
}
