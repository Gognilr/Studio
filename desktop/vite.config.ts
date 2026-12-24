import { defineConfig } from 'vitest/config';
import vue from '@vitejs/plugin-vue';

if (process.env.VITEST && process.env.NODE_ENV === 'production') {
  process.env.NODE_ENV = 'test';
}

export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  test: {
    environment: 'happy-dom',
    include: ['src/__tests__/**/*.test.ts'],
  },
});
