/**
 * @jest-environment jsdom
 */
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { SupportedExt } from '../../common/types'
import { setup } from '../../locales'
import listenIpc from '../../renderer/ipc/listen'
import actions from '../../renderer/store/actionCreaters'
import store from '../../renderer/store/store'

jest.mock('../../bridge/web', () => {
  const imagineAPI = jest.requireActual('../../bridge/tauri').createTauriAPI()
  imagineAPI.logger.error = jest.fn()
  return { imagineAPI }
})
jest.mock('../../renderer/components/Messager', () => ({ showMessage: jest.fn() }))
// Jest maps all Tauri API entry points to the same stub.
jest.mock('@tauri-apps/api/window', () => ({
  ...jest.requireActual('@tauri-apps/api/window'),
  getCurrentWindow: jest.fn(),
  invoke: jest.fn(),
}))

const dialog = invoke as jest.Mock
const currentWindow = getCurrentWindow as jest.Mock
const register = jest.fn()
const requestClose = (preventDefault = jest.fn()): Promise<void> => (
  register.mock.calls[0][0]({ preventDefault })
)

beforeEach(async () => {
  jest.clearAllMocks()
  setup('zh')
  store.dispatch(actions.taskClear())
  currentWindow.mockReturnValue({ onCloseRequested: register })
  await listenIpc()
  const image = {
    id: 'source', url: 'image.png', originalName: 'image.png', size: 100, ext: SupportedExt.png,
  }
  store.dispatch(actions.taskAdd([image]))
  store.dispatch(actions.taskOptimizeSuccess(image.id, { ...image, id: 'output' }))
})

test('waits for the dialog, blocks duplicate requests and allows retry after cancel', async () => {
  let answer!: (result: string) => void
  dialog.mockReturnValueOnce(new Promise<string>((resolve) => { answer = resolve }))
  const cancel = jest.fn()
  const first = requestClose(cancel)
  const duplicate = jest.fn()
  await requestClose(duplicate)
  expect(duplicate).toHaveBeenCalled()
  expect(dialog).toHaveBeenCalledTimes(1)
  expect(dialog).toHaveBeenCalledWith('plugin:dialog|message', expect.objectContaining({
    message: expect.stringContaining('1 张'),
    buttons: { OkCancelCustom: ['仍然关闭', '取消'] },
  }))
  answer('取消')
  await first
  expect(cancel).toHaveBeenCalled()

  dialog.mockResolvedValueOnce('仍然关闭')
  const confirmed = jest.fn()
  await requestClose(confirmed)
  expect(confirmed).not.toHaveBeenCalled()
})

test('does not prompt after the current result has been saved', async () => {
  store.dispatch(actions.taskSaved(['output']))
  const prevent = jest.fn()
  await requestClose(prevent)
  expect(dialog).not.toHaveBeenCalled()
  expect(prevent).not.toHaveBeenCalled()
})

test('keeps the window open if the native dialog fails', async () => {
  dialog.mockRejectedValueOnce(new Error('dialog failed'))
  const prevent = jest.fn()
  await requestClose(prevent)
  expect(prevent).toHaveBeenCalled()
})
