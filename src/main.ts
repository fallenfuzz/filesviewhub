import { mount } from 'svelte'
import { convertFileSrc } from '@tauri-apps/api/core'
import '@fontsource-variable/golos-text'
import './app.css'
import App from './App.svelte'
import ReviewWindow from './lib/ReviewWindow.svelte'
import { noResendOnLeave } from './lib/leaving'

// Before any command: a reload sends no command again (`leaving.ts`).
noResendOnLeave(window, convertFileSrc('', 'ipc'))

// The Review window loads the same page with `?review`.
const review = new URLSearchParams(location.search).has('review')
export default mount(review ? ReviewWindow : App, { target: document.getElementById('app')! })
