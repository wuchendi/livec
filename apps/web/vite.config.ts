import tailwindcss from '@tailwindcss/vite'
import { tanstackRouter } from '@tanstack/router-plugin/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vitest/config'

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
  ],
  resolve: { tsconfigPaths: true },
  server: { host: '0.0.0.0', allowedHosts: ['.example.com'] },
  test: {
    environment: 'happy-dom',
    setupFiles: 'src/test-setup.ts',
    coverage: { include: ['src/features/**', 'src/shared/lib/**'] },
  },
})
