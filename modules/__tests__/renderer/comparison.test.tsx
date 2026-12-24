/** @jest-environment jsdom */
import React from 'react'
import ReactDOM from 'react-dom'
import { act } from 'react-dom/test-utils'
import { Provider } from 'react-redux'
import { imagineAPI } from '../../bridge/web'
import { IImageFile, SupportedExt } from '../../common/types'
import { setup } from '../../locales'
import Alone from '../../renderer/containers/Alone'
import actions from '../../renderer/store/actionCreaters'
import { createStore } from '../../renderer/store/store'

jest.mock('../../bridge/web', () => ({
  imagineAPI: {
    preview: jest.fn(),
    ipcSend: jest.fn(),
    logger: { error: jest.fn() },
  },
}))
jest.mock('../../renderer/containers/Alone.less', () => ({}))
jest.mock('../../renderer/components/ImageViewer.less', () => ({}))
jest.mock('../../renderer/components/RadioGroup.less', () => ({}))
jest.mock('../../renderer/components/Modal', () => ({ children }: React.PropsWithChildren<unknown>) => children)
jest.mock('../../renderer/components/Icon', () => function MockIcon() { return null })
jest.mock('../../renderer/components/TargetTypeSelect', () => function MockTargetTypeSelect() { return null })
jest.mock('../../renderer/components/ImageOptions', () => function MockImageOptions() { return null })
jest.mock('../../renderer/components/SizeReduce', () => function MockSizeReduce() { return null })
jest.mock('../../renderer/components/AnimationBadge', () => function MockAnimationBadge() { return null })
jest.mock('react-compare-slider', () => ({}), { virtual: true })

const image: IImageFile = {
  id: 'a', url: 'source.jpg', ext: SupportedExt.jpg, originalName: 'source.jpg', size: 100,
}
const output = { ...image, id: 'b', url: 'result.jpg' }
const root = document.createElement('div')

function openTask(source = image) {
  const store = createStore()
  store.dispatch(actions.taskAdd([source]))
  store.dispatch(actions.taskDetail(source.id))
  act(() => { ReactDOM.render(<Provider store={store}><Alone /></Provider>, root) })
  return store
}

beforeEach(() => {
  setup('en')
  jest.useFakeTimers()
})
afterEach(() => {
  act(() => { ReactDOM.unmountComponentAtNode(root) })
  jest.useRealTimers()
})

test('pending and encoding end in an error, the original and a successful retry still display', () => {
  const store = openTask()
  const status = () => root.querySelector('[role=status]')?.textContent
  expect(status()).toBe('Waiting to optimize')
  act(() => { store.dispatch(actions.taskOptimizeStart(image.id)) })
  expect(status()).toBe('Optimizing image')
  act(() => { store.dispatch(actions.taskOptimizeFail(image.id)) })
  expect(status()).toBeUndefined()
  expect(root.querySelector('[role=alert]')?.textContent).toBe('Optimization failed')
  const tabs = root.querySelectorAll<HTMLElement>('.original-check .radio-item')
  act(() => { tabs[0].click() })
  expect(root.querySelector('img')?.getAttribute('src')).toBe(image.url)
  act(() => { tabs[2].click() })
  expect(root.querySelector('[role=alert]')).toBeTruthy()
  act(() => { tabs[1].click() })
  act(() => { store.dispatch(actions.taskUpdateOptions(image.id, { quality: 80 })) })
  expect(status()).toBe('Waiting to optimize')
  act(() => { store.dispatch(actions.taskOptimizeSuccess(image.id, output)) })
  expect(root.querySelector('img')?.getAttribute('src')).toBe(output.url)
  expect(root.querySelector('[role=alert]')).toBeNull()
})

test('a broken image does not hide later successful encodes', () => {
  const store = openTask()
  act(() => { store.dispatch(actions.taskOptimizeSuccess(image.id, output)) })
  act(() => { root.querySelector('img')?.dispatchEvent(new Event('error')) })
  expect(root.querySelector('[role=alert]')?.textContent).toBe('Could not load the preview')
  act(() => { store.dispatch(actions.taskOptimizeSuccess(image.id, { ...output, url: 'new.jpg' })) })
  expect(root.querySelector('img')?.getAttribute('src')).toBe('new.jpg')
})

test('preview generation is a separate loading state', async () => {
  const store = openTask()
  const preview = imagineAPI.preview as jest.Mock
  preview.mockResolvedValueOnce('decoded.png')
  act(() => { store.dispatch(actions.taskOptimizeSuccess(image.id, { ...output, ext: SupportedExt.heic })) })
  expect(root.querySelector('[role=status]')?.textContent).toBe('Loading preview')
  await act(async () => { jest.advanceTimersByTime(1) })
  expect(root.querySelector('img')?.getAttribute('src')).toBe('decoded.png')
})

test('a rejected PDF preview ends the loading state even when the result is available', async () => {
  const preview = imagineAPI.preview as jest.Mock
  preview.mockRejectedValueOnce(new Error('Could not render PDF'))
  const store = openTask({ ...image, ext: SupportedExt.pdf, url: 'source.pdf' })
  act(() => { store.dispatch(actions.taskOptimizeSuccess(image.id, output)) })
  const tabs = root.querySelectorAll<HTMLElement>('.original-check .radio-item')
  act(() => { tabs[0].click() })
  await act(async () => { jest.advanceTimersByTime(1) })
  expect(root.querySelector('[role=status]')).toBeNull()
  expect(root.querySelector('[role=alert]')?.textContent).toBe('Could not load the preview')
  act(() => { tabs[1].click() })
  expect(root.querySelector('img')?.getAttribute('src')).toBe(output.url)
})

test('detail header exposes basename, resolution, save dropdown, settings button and Escape guard', () => {
  const store = openTask({ ...image, originalName: '/Users/demo/photos/sunset.jpg' })
  expect(root.querySelector('.alone-filename')?.textContent).toBe('sunset.jpg')
  const saveBtn = root.querySelector<HTMLButtonElement>('.alone-save-btn')
  expect(saveBtn?.disabled).toBe(true)

  act(() => { store.dispatch(actions.taskOptimizeSuccess(image.id, output)) })
  expect(saveBtn?.disabled).toBe(false)

  const img = root.querySelector('img') as HTMLImageElement
  Object.defineProperty(img, 'naturalWidth', { value: 1920, configurable: true })
  Object.defineProperty(img, 'naturalHeight', { value: 1080, configurable: true })
  act(() => { img.dispatchEvent(new Event('load')) })
  expect(root.querySelector('.alone-resolution')?.textContent).toBe('1920 × 1080')

  act(() => { saveBtn?.click() })
  expect(root.querySelectorAll('.alone-save-menu [role=menuitem]').length).toBe(3)
  act(() => { window.dispatchEvent(new KeyboardEvent('keyup', { keyCode: 27 })) })
  expect(root.querySelector('.alone-save-menu')).toBeNull()
  expect(store.getState().globals.activeId).toBe(image.id)

  const settingsBtn = root.querySelector<HTMLButtonElement>('.alone-settings-btn')
  act(() => { settingsBtn?.click() })
  expect(store.getState().globals.optionsVisible).toBe(true)
  act(() => { window.dispatchEvent(new KeyboardEvent('keyup', { keyCode: 27 })) })
  expect(store.getState().globals.activeId).toBe(image.id)

  act(() => { store.dispatch(actions.optionsVisible(false)) })
  act(() => { window.dispatchEvent(new KeyboardEvent('keyup', { keyCode: 27 })) })
  expect(store.getState().globals.activeId).toBeNull()
})
