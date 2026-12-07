import { createApp } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { installTauriNativeDragBridge } from './tauriBridge'
import {
  ElAlert,
  ElButton,
  ElCheckbox,
  ElConfigProvider,
  ElDialog,
  ElDropdown,
  ElDropdownItem,
  ElDropdownMenu,
  ElForm,
  ElFormItem,
  ElIcon,
  ElInput,
  ElInputNumber,
  ElOption,
  ElPopover,
  ElProgress,
  ElSegmented,
  ElSelect,
  ElSwitch,
  ElTag,
  ElTooltip,
} from 'element-plus'
import 'element-plus/dist/index.css'
import './styles.css'
import './lumen.css'
import './dark.css'
import App from './App.vue'
import { initLocale } from './i18n'
import { initTheme } from './theme'

const app = createApp(App)

const components = [
  ElAlert,
  ElButton,
  ElCheckbox,
  ElConfigProvider,
  ElDialog,
  ElDropdown,
  ElDropdownItem,
  ElDropdownMenu,
  ElForm,
  ElFormItem,
  ElIcon,
  ElInput,
  ElInputNumber,
  ElOption,
  ElPopover,
  ElProgress,
  ElSegmented,
  ElSelect,
  ElSwitch,
  ElTag,
  ElTooltip,
]
for (const component of components) {
  app.component(component.name!, component)
}

async function bootstrap() {
  await Promise.all([initLocale(), initTheme()])
  const isTopTauri = isTauri() && window.top === window
  if (isTopTauri) {
    // Install native drag bindings & event listeners before mounting views so
    // SftpView's onMounted subscription immediately sees nativeDragHost().
    await installTauriNativeDragBridge()
  }
  app.mount('#app')
  try {
    ;(window as Window & { __chemsshAppReady?: () => void }).__chemsshAppReady?.()
  } catch {
    // The bridge is absent when the UI runs in an ordinary browser.
  }
  if (isTopTauri) {
    void invoke('window_ready', { maximize: true }).catch(() => {
      // Rust fallback timer guarantees the window becomes visible.
    })
  }
}

void bootstrap()
