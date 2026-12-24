/** @jest-environment jsdom */
import React from 'react'
import ReactDOM from 'react-dom'
import { act, Simulate } from 'react-dom/test-utils'
import { Provider } from 'react-redux'
import { SupportedExt } from '../../common/types'
import { setup } from '../../locales'
import Settings from '../../renderer/containers/Settings'
import { applyAppearance, getSettings, saveSettings } from '../../renderer/store/storage'
import actions from '../../renderer/store/actionCreaters'
import { createStore } from '../../renderer/store/store'

jest.mock('../../bridge/web', () => ({
  imagineAPI: { ipcSendSync: jest.fn(), ipcSend: jest.fn(), logger: { error: jest.fn() } },
}))
jest.mock('../../renderer/components/Modal', () => ({ children }: React.PropsWithChildren<unknown>) => children)
jest.mock('../../renderer/components/Icon', () => function MockIcon() { return null })
jest.mock('../../renderer/components/HDRMappingPicker.less', () => ({}))
jest.mock('../../renderer/components/ImageOptions.less', () => ({}))
jest.mock('../../renderer/components/Ranger.less', () => ({}))
jest.mock('../../renderer/components/Select.less', () => ({}))
jest.mock('../../renderer/containers/Settings.less', () => ({}))

const root = document.createElement('div')
const tabs = () => Array.from(root.querySelectorAll<HTMLButtonElement>('[role=tab]'))
const clickTab = (index: number) => act(() => { tabs()[index].click() })
function field(selector: string) {
  const element = root.querySelector<HTMLInputElement | HTMLSelectElement>(selector)
  if (!element) throw new Error(selector)
  return element
}
function change(selector: string, value: string) {
  const input = field(selector)
  input.value = value
  act(() => { Simulate.change(input) })
}

function renderSettings() {
  setup('zh')
  document.body.appendChild(root)
  const store = createStore()
  store.dispatch(actions.optionsVisible(true))
  store.dispatch(actions.taskAdd([{
    id: 'a', url: 'source.jpg', ext: SupportedExt.jpg, originalName: 'source.jpg', size: 100,
  }]))
  act(() => { ReactDOM.render(<Provider store={store}><Settings /></Provider>, root) })
  return store
}

afterEach(() => {
  act(() => { ReactDOM.unmountComponentAtNode(root) })
  root.remove()
  localStorage.clear()
  applyAppearance()
})

test('the five tabs share keyboard focus and navigation leaves current tasks alone', () => {
  const store = renderSettings()
  const { tasks } = store.getState()
  expect(tabs().map((tab) => tab.textContent)).toEqual(['通用', '默认格式', '输出参数', 'HDR', 'PDF'])
  expect(field('#show-output-total')).toBeTruthy()
  for (const [from, key, to] of [[0, 'ArrowLeft', 4], [4, 'Home', 0], [0, 'ArrowRight', 1], [1, 'End', 4]] as const) {
    act(() => { Simulate.keyDown(tabs()[from], { key }) })
    expect(document.activeElement).toBe(tabs()[to])
    expect(tabs()[to].getAttribute('aria-selected')).toBe('true')
    expect(root.querySelector('[role=tabpanel]')?.getAttribute('aria-labelledby')).toBe(tabs()[to].id)
  }
  expect(root.querySelector('#show-output-total')).toBeNull()
  expect(store.getState().tasks).toBe(tasks)
})

test('format, matrix, HDR and custom PDF preferences survive switching tabs', () => {
  const store = renderSettings()
  clickTab(1)
  change('select[aria-label="JPEG"]', 'webp')
  clickTab(2)
  act(() => { field('#quality-matrix-enabled').click() })
  change('[aria-label="JPEG → WebP"]', '90')
  clickTab(3)
  act(() => { field('#hdr-vivid').click() })
  clickTab(4)
  change('#pdf-dpi', '2')
  expect(store.getState().globals.outputPreferences.pdfDpi).toBe(150)
  change('#pdf-dpi', '240')
  clickTab(1)
  expect(field('select[aria-label="JPEG"]').value).toBe('webp')
  clickTab(2)
  expect(field('[aria-label="JPEG → WebP"]').value).toBe('90')
  clickTab(3)
  expect(field('#hdr-vivid').matches(':checked')).toBe(true)
  clickTab(4)
  expect(field('#pdf-dpi').value).toBe('240')
  change('#pdf-dpi', '601')
  act(() => { Simulate.blur(field('#pdf-dpi')) })
  expect(field('#pdf-dpi').value).toBe('240')
  expect(store.getState().tasks[0].options.exportExt).toBe(SupportedExt.jpg)
})

test('appearance applies immediately, persists across tabs and leaves tasks and preferences intact', () => {
  saveSettings({ language: 'zh', concurrency: 2 })
  const store = renderSettings()
  const { tasks } = store.getState()
  const html = document.documentElement
  expect(field('#classic').matches(':checked')).toBe(true)
  for (const mode of ['modernDark', 'modernLight', 'classic']) {
    act(() => { field(`#${mode}`).click() })
    const expected = mode === 'classic' ? undefined : mode
    expect(html.dataset.appearance).toBe(expected)
    expect(getSettings()).toMatchObject({ appearance: mode, language: 'zh', concurrency: 2 })
    clickTab(3)
    clickTab(0)
    expect(field(`#${mode}`).matches(':checked')).toBe(true)
    applyAppearance()
    applyAppearance(getSettings().appearance)
    expect(html.dataset.appearance).toBe(expected)
  }
  expect(store.getState().tasks).toBe(tasks)
})

test('an unknown saved appearance falls back to Classic', () => {
  localStorage.setItem('settings-v1', JSON.stringify({ appearance: 'invalid' }))
  applyAppearance(getSettings().appearance)
  renderSettings()
  expect(field('#classic').matches(':checked')).toBe(true)
  expect(document.documentElement.dataset.appearance).toBeUndefined()
})
