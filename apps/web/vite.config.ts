import tailwindcss from '@tailwindcss/vite'
import { tanstackRouter } from '@tanstack/router-plugin/vite'
import react from '@vitejs/plugin-react'
import type { Plugin } from 'vite'
import { loadEnv } from 'vite'
import { defineConfig } from 'vitest/config'

const { LIVEC_DOMAIN } = loadEnv(
  '',
  `${import.meta.dirname}/../..`,
  'LIVEC_DOMAIN',
)

/** The library that finds people sends statistics about its use to its maker. This empties its list before each request, so none is made. */
const withoutStatistics = (): Plugin => ({
  name: 'without-statistics',
  transform: {
    filter: { id: /tasks-vision\/vision_bundle\.mjs$/ },
    handler(code) {
      const send = 'flush(t,e){if(this.error)'
      if (code.split(send).length !== 2)
        this.error('Find out how this version sends its statistics')
      return {
        code: code.replace(send, 'flush(t,e){this.j=[];if(this.error)'),
        map: null,
      }
    },
  },
})

export default defineConfig({
  plugins: [
    // Must come before react()
    tanstackRouter({
      target: 'react',
      routesDirectory: 'src/app/routes',
      generatedRouteTree: 'src/app/routeTree.gen.ts',
      autoCodeSplitting: true,
    }),
    react(),
    tailwindcss(),
    withoutStatistics(),
  ],
  worker: { format: 'es', plugins: () => [withoutStatistics()] },
  // Plugins do not see what is optimized
  optimizeDeps: { exclude: ['@mediapipe/tasks-vision'] },
  resolve: { tsconfigPaths: true },
  server: {
    host: '0.0.0.0',
    allowedHosts: LIVEC_DOMAIN ? [LIVEC_DOMAIN] : [],
  },
  test: {
    environment: 'happy-dom',
    setupFiles: 'src/test-setup.ts',
    coverage: { include: ['src/features/**', 'src/shared/lib/**'] },
  },
})
