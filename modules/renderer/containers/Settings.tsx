import React, { useCallback, useEffect } from 'react'
import { connect, useStore } from 'react-redux'
import { defaultDropsAnimation } from '../../common/task'
import {
  SupportedExt,
  usesPalette,
  IOptimizeOptions,
  IDefaultOptions,
  IOutputPreferences,
  IState,
} from '../../common/types'
import Icon from '../components/Icon'
import Modal from '../components/Modal'
import Select from '../components/Select'
import ImageOptions from '../components/ImageOptions'
import HDRMappingPicker from '../components/HDRMappingPicker'
import actions from '../store/actionCreaters'
import * as storage from '../store/storage'
import { confirmAnimationLoss, imagineAPI } from '../../bridge/web'
import __ from '../../locales'
import pkg from '../../../package.json'

import './Settings.less'

const isMac = navigator.platform.toLowerCase().includes('mac')

const INPUT_EXTS: { ext: SupportedExt, label: string }[] = [
  { ext: SupportedExt.jpg, label: 'JPEG' },
  { ext: SupportedExt.png, label: 'PNG' },
  { ext: SupportedExt.webp, label: 'WebP' },
  { ext: SupportedExt.gif, label: 'GIF' },
  { ext: SupportedExt.avif, label: 'AVIF' },
  { ext: SupportedExt.heic, label: 'HEIC' },
  { ext: SupportedExt.bmp, label: 'BMP' },
  { ext: SupportedExt.pdf, label: 'PDF' },
  ...(isMac ? [{ ext: SupportedExt.raw, label: 'RAW' }] : []),
]

const OUTPUT_EXTS: { ext: SupportedExt, label: string }[] = [
  { ext: SupportedExt.jpg, label: 'JPEG' },
  { ext: SupportedExt.png, label: 'PNG' },
  { ext: SupportedExt.webp, label: 'WebP' },
  { ext: SupportedExt.gif, label: 'GIF' },
  { ext: SupportedExt.avif, label: 'AVIF' },
  { ext: SupportedExt.heic, label: 'HEIC' },
]

const LANGUAGES: { code: string, label: string }[] = [
  { code: 'zh', label: '中文' },
  { code: 'en', label: 'English' },
  { code: 'es', label: 'Español' },
  { code: 'fr', label: 'Français' },
  { code: 'de', label: 'Deutsch' },
  { code: 'it', label: 'Italiano' },
  { code: 'nl', label: 'Nederlands' },
  { code: 'pl', label: 'Polski' },
  { code: 'ru', label: 'Русский' },
  { code: 'sv', label: 'Svenska' },
  { code: 'hr', label: 'Hrvatski' },
  { code: 'sr', label: 'Српски' },
  { code: 'ar', label: 'العربية' },
  { code: 'fa', label: 'فارسی' },
]

const cpuCount = Math.max((navigator.hardwareConcurrency || 2) - 1, 1)

function storeset(key: string, value: unknown) {
  imagineAPI?.ipcSend('store-set' as never, { key, value } as never)
}

function storeget<T>(key: string, def: T): T {
  return (imagineAPI?.ipcSendSync('store-get' as never, { key, def } as never) ?? def) as T
}

interface IProps {
  visible: boolean
  preferences: IOutputPreferences
  optionsMap: IDefaultOptions
}

interface IDispatchProps {
  onOptionsChange(ext: SupportedExt, options: IOptimizeOptions): void
  onPreferencesChange(change: Partial<IOutputPreferences>): void
  onApply(): void
  onClose(): void
}

function Toggle({ id, label, ...input }: React.InputHTMLAttributes<HTMLInputElement> & { id: string, label: string }) {
  return (
    <div className="settings-row">
      <label htmlFor={id}>
        {label}
        <input {...input} id={id} type="checkbox" />
      </label>
    </div>
  )
}

function ConfigToggle({ configKey, label }: { configKey: string, label: string }) {
  return (
    <Toggle
      id={configKey}
      label={label}
      defaultChecked={storeget(configKey, true)}
      onChange={(e) => storeset(configKey, e.target.checked)}
    />
  )
}

function QualityMatrixTable({
  preferences, optionsMap, onPreferencesChange,
}: Pick<IProps, 'preferences' | 'optionsMap'> & Pick<IDispatchProps, 'onPreferencesChange'>) {
  return (
    <>
      <p className="section-desc">{__('quality_matrix_hint')}</p>
      <table className="quality-matrix">
        <thead>
          <tr>
            <th scope="col">{__('input_format')}</th>
            {OUTPUT_EXTS.map(({ ext, label }) => (
              <th scope="col" key={ext}>
                {`${label} ${usesPalette(ext) ? __('colors') : '%'}`}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {INPUT_EXTS.map(({ ext: source, label: sourceLabel }) => (
            <tr key={source}>
              <th scope="row">{sourceLabel}</th>
              {OUTPUT_EXTS.map(({ ext: target, label: targetLabel }) => {
                const palette = usesPalette(target)
                const row = preferences.qualityMatrix[source]
                const fallback = optionsMap[target][palette ? 'color' : 'quality']
                return (
                  <td key={target}>
                    <input
                      type="number"
                      min={palette ? 2 : 10}
                      max={palette ? 256 : 100}
                      aria-label={`${sourceLabel} → ${targetLabel}`}
                      placeholder={String(fallback)}
                      defaultValue={row?.[target] ?? ''}
                      onChange={({ currentTarget: field }) => {
                        if (!field.validity.valid) return
                        const value = field.value === '' ? undefined : field.valueAsNumber
                        if (value !== row?.[target]) {
                          onPreferencesChange({
                            qualityMatrix: {
                              ...preferences.qualityMatrix,
                              [source]: { ...row, [target]: value },
                            },
                          })
                        }
                      }}
                      onBlur={(e) => {
                        const field = e.currentTarget
                        if (!field.validity.valid) field.value = String(row?.[target] ?? '')
                      }}
                      onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur() }}
                    />
                  </td>
                )
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </>
  )
}

const PDF_DPI_PRESETS = [72, 150, 300]

function PdfSettingsSection({
  preferences, onPreferencesChange,
}: Pick<IProps, 'preferences'> & Pick<IDispatchProps, 'onPreferencesChange'>) {
  const dpi = preferences.pdfDpi ?? 150
  const whiteBg = preferences.pdfWhiteBg ?? true
  const [draft, setDraft] = React.useState<string | null>(null)

  return (
    <section>
      <h2>{__('pdf_rendering')}</h2>
      <div className="settings-row">
        <label htmlFor="pdf-dpi-preset">{__('pdf_dpi')}</label>
        <Select
          id="pdf-dpi-preset"
          value={PDF_DPI_PRESETS.includes(dpi) ? dpi : 'custom'}
          onChange={(e) => onPreferencesChange({ pdfDpi: Number(e.target.value) || 200 })}
        >
          {PDF_DPI_PRESETS.map((p) => (
            <option key={p} value={p}>{`${p} PPI`}</option>
          ))}
          <option value="custom">{__('pdf_dpi_custom')}</option>
        </Select>
      </div>
      <div className="settings-row">
        <label htmlFor="pdf-dpi">{`${__('pdf_dpi_custom')} (36–600 PPI)`}</label>
        <input
          id="pdf-dpi"
          type="number"
          min={36}
          max={600}
          value={draft ?? dpi}
          onChange={({ currentTarget }) => {
            setDraft(currentTarget.value)
            if (currentTarget.validity.valid && currentTarget.value) {
              onPreferencesChange({ pdfDpi: currentTarget.valueAsNumber })
            }
          }}
          onBlur={() => setDraft(null)}
          onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur() }}
        />
        <span className="pdf-dpi-unit">PPI</span>
      </div>
      <Toggle
        id="pdf-white-bg"
        label={__('pdf_white_bg')}
        checked={whiteBg}
        onChange={(e) => onPreferencesChange({ pdfWhiteBg: e.target.checked })}
      />
      <p className="section-desc">{__('pdf_settings_desc')}</p>
    </section>
  )
}

const tabs = [
  {
    id: 'general',
    path: 'M12 8a4 4 0 1 0 0 8 4 4 0 1 0 0-8 M10 2h4l.6 3 2 .9 2.6-1.3 2 3.5-2.3 2v3.8l2.3 2-2 3.5-2.6-1.3-2 .9-.6 3h-4l-.6-3-2-.9-2.6 1.3-2-3.5 2.3-2v-3.8l-2.3-2 2-3.5 2.6 1.3 2-.9Z',
  },
  { id: 'format_mapping', path: 'M3 10a9 9 0 0 1 17-2l1 2m0-5v5h-5M21 14a9 9 0 0 1-17 2l-1-2m0 5v-5h5' },
  { id: 'output_options', path: 'M2 6h10m4 0h6M2 12h4m4 0h12M2 18h12m4 0h4M12 6a2 2 0 1 0 4 0 2 2 0 1 0-4 0M6 12a2 2 0 1 0 4 0 2 2 0 1 0-4 0M14 18a2 2 0 1 0 4 0 2 2 0 1 0-4 0' },
  { id: 'HDR', path: 'M12 7a5 5 0 1 0 0 10 5 5 0 1 0 0-10M12 1v2m0 18v2M1 12h2m18 0h2M4 4l1.6 1.6m12.8 12.8L20 20M4 20l1.6-1.6M18.4 5.6L20 4' },
  { id: 'PDF', path: 'M5 4q0-2 2-2h7l5 5v13q0 2-2 2H7q-2 0-2-2ZM14 2v6h5M9 12h6m-6 4h6' },
] as const

type SettingsTab = typeof tabs[number]['id']

function SettingsTabs({ active, select }: { active: SettingsTab, select(tab: SettingsTab): void }) {
  return (
    <div className="settings-tabs" role="tablist" aria-label={__('settings')}>
      {tabs.map(({ id, path }, index) => (
        <button
          type="button"
          role="tab"
          key={id}
          id={`tab-${id}`}
          aria-controls="settings-panel"
          aria-selected={active === id}
          tabIndex={active === id ? 0 : -1}
          onClick={() => select(id)}
          onKeyDown={(event) => {
            let next = index
            switch (event.key) {
              case 'ArrowLeft': next = (index + tabs.length - 1) % tabs.length; break
              case 'ArrowRight': next = (index + 1) % tabs.length; break
              case 'Home': next = 0; break
              case 'End': next = tabs.length - 1; break
              default: return
            }
            event.preventDefault()
            select(tabs[next].id)
            document.getElementById(`tab-${tabs[next].id}`)?.focus()
          }}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d={path} /></svg>
          {id === 'HDR' || id === 'PDF' ? id : __(id)}
        </button>
      ))}
    </div>
  )
}

function AppearancePicker() {
  const [selected, setSelected] = React.useState(() => {
    const { appearance } = storage.getSettings()
    return appearance && storage.appearances.includes(appearance) ? appearance : 'classic'
  })

  return (
    <fieldset className="appearance">
      <legend>{__('appearance')}</legend>
      <div className="appearance-options">
        {storage.appearances.map((mode) => (
          <label key={mode} htmlFor={mode}>
            <input
              type="radio"
              name="appearance"
              id={mode}
              value={mode}
              checked={selected === mode}
              onChange={() => {
                setSelected(mode)
                storage.applyAppearance(mode)
                storage.saveSettings({ appearance: mode })
              }}
            />
            <span className={`sample ${mode}`} aria-hidden="true">
              <span className="sample-window">
                <i />
                <i />
                <i />
              </span>
            </span>
            <span>{__(mode)}</span>
          </label>
        ))}
      </div>
    </fieldset>
  )
}

function Settings(props: IProps & IDispatchProps) {
  const {
    visible, optionsMap, preferences, onPreferencesChange, onOptionsChange, onApply, onClose,
  } = props

  useEffect(() => {
    if (!visible) return undefined

    const handleKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose()
    }
    window.addEventListener('keyup', handleKey)
    return () => window.removeEventListener('keyup', handleKey)
  }, [visible, onClose])

  const handleLanguageChange = useCallback((e: React.ChangeEvent<HTMLSelectElement>) => {
    storage.saveSettings({ language: e.target.value })
    // locale strings are resolved once at boot; reload to apply
    window.location.reload()
  }, [])

  const handleConcurrencyChange = useCallback((e: React.ChangeEvent<HTMLSelectElement>) => {
    storage.saveSettings({ concurrency: Number(e.target.value) || 0 })
  }, [])

  const store = useStore<IState>()
  const handleApply = async () => {
    const { tasks, globals } = store.getState()
    const affected = tasks.filter((task) => defaultDropsAnimation(task.image, globals.defaultOptions))
    if (affected.length && !await confirmAnimationLoss(__('apply_static_defaults', affected.length))) return
    onApply()
  }

  const settings = storage.getSettings()
  const [tab, setTab] = React.useState<SettingsTab>('general')

  return (
    <Modal className="settings-modal" visible={visible} onClose={onClose}>
      <div className="settings-page">
        {/* header shares the row with the modal back button (and keeps
            the window draggable while settings cover the action bar) */}
        <header
          data-tauri-drag-region="deep"
          className={isMac ? 'settings-header -mac' : 'settings-header'}
          style={{ paddingLeft: navigator.platform.startsWith('Mac') ? '135px' : '55px' }}
        >
          <h1>{__('settings')}</h1>
          {tab !== 'general' && (
            <button type="button" className="apply-button" onClick={handleApply}>
              <Icon name="doneall" />
              <span>{__('apply_existing')}</span>
            </button>
          )}
        </header>

        <SettingsTabs active={tab} select={setTab} />
        <div id="settings-panel" key={tab} role="tabpanel" aria-labelledby={`tab-${tab}`} tabIndex={0}>
          {tab === 'general' && (
            <>
              <section><AppearancePicker /></section>
              <section>
                <div className="settings-row">
                  <span className="row-label">{__('language')}</span>
                  <Select aria-label={__('language')} value={settings.language || 'auto'} onChange={handleLanguageChange}>
                    <option value="auto">{__('language_auto')}</option>
                    {LANGUAGES.map(({ code, label }) => (
                      <option key={code} value={code}>{label}</option>
                    ))}
                  </Select>
                </div>
                <div className="settings-row">
                  <span className="row-label">{__('concurrency')}</span>
                  <Select
                    aria-label={__('concurrency')}
                    defaultValue={String(settings.concurrency || 0)}
                    onChange={handleConcurrencyChange}
                  >
                    <option value="0">{__('concurrency_auto', cpuCount)}</option>
                    {Array.from({ length: Math.max(navigator.hardwareConcurrency || 2, 4) }, (_, i) => i + 1)
                      .map((n) => <option key={n} value={String(n)}>{n}</option>)}
                  </Select>
                </div>
              </section>
              <section>
                <Toggle
                  id="show-output-total"
                  label={__('show_output_total')}
                  checked={preferences.showOutputTotal}
                  onChange={(e) => onPreferencesChange({ showOutputTotal: e.target.checked })}
                />
                <ConfigToggle configKey="checkupdate" label={__('check_update')} />
              </section>
              <footer>
                <button
                  type="button"
                  className="app-version"
                  onClick={() => imagineAPI.ipcSend('about' as never, 1 as never)}
                >
                  Imagine+ v
                  {pkg.version}
                </button>
              </footer>
            </>
          )}
          {tab === 'format_mapping' && (
            <section>
              <p className="section-desc">{__('format_mapping_desc')}</p>
              <div className="format-grid">
                {INPUT_EXTS.map(({ ext, label }) => (
                  <div className="settings-row" key={ext}>
                    <span className={`row-label format-${ext}`}>{label}</span>
                    <span aria-hidden="true">→</span>
                    <Select
                      aria-label={label}
                      value={optionsMap[ext].exportExt || ext}
                      onChange={(e) => onOptionsChange(ext, {
                        ...optionsMap[ext],
                        exportExt: e.target.value as SupportedExt,
                      })}
                    >
                      {OUTPUT_EXTS.map((target) => (
                        <option key={target.ext} value={target.ext}>{target.label}</option>
                      ))}
                    </Select>
                  </div>
                ))}
              </div>
            </section>
          )}
          {tab === 'output_options' && (
            <>
              <section>
                <Toggle
                  id="quality-matrix-enabled"
                  label={__('quality_matrix')}
                  checked={preferences.matrixEnabled}
                  onChange={(e) => onPreferencesChange({ matrixEnabled: e.target.checked })}
                />
                {preferences.matrixEnabled ? (
                  <QualityMatrixTable
                    preferences={preferences}
                    optionsMap={optionsMap}
                    onPreferencesChange={onPreferencesChange}
                  />
                ) : OUTPUT_EXTS.map(({ ext, label }) => (
                  <div className="settings-row" key={ext}>
                    <span className={`row-label format-${ext}`}>{label}</span>
                    <ImageOptions
                      precision
                      ext={ext}
                      options={optionsMap[ext]}
                      onChange={(options) => onOptionsChange(ext, options)}
                    />
                  </div>
                ))}
              </section>
              <section>
                <ConfigToggle configKey="keepmeta" label={__('keep_metadata')} />
                <ConfigToggle configKey="progressive" label={__('progressive_enc')} />
              </section>
            </>
          )}
          {tab === 'HDR' && (
            <>
              <section>
                <HDRMappingPicker
                  vivid={preferences.vividHdr ?? false}
                  onChange={(vividHdr) => onPreferencesChange({ vividHdr })}
                />
              </section>
              <section>
                <Toggle
                  id="hdr-preview"
                  label={__('hdr_preview')}
                  checked={preferences.hdrPreview ?? true}
                  onChange={(e) => onPreferencesChange({ hdrPreview: e.target.checked })}
                />
                <ConfigToggle configKey="keep10bit" label={__('keep_10bit')} />
              </section>
            </>
          )}
          {tab === 'PDF' && (
            <PdfSettingsSection
              preferences={preferences}
              onPreferencesChange={onPreferencesChange}
            />
          )}
        </div>
      </div>
    </Modal>
  )
}

export default connect<IProps, IDispatchProps, Record<string, never>, IState>(
  (state) => ({
    preferences: state.globals.outputPreferences,
    visible: state.globals.optionsVisible,
    optionsMap: state.globals.defaultOptions,
  }),
  (dispatch) => ({
    onOptionsChange(ext: SupportedExt, options: IOptimizeOptions) {
      dispatch(actions.defaultOptions({ ext, options }))
    },
    onPreferencesChange(change) {
      dispatch(actions.outputPreferences(change))
    },
    onApply() {
      dispatch(actions.optionsApply())
    },
    onClose() {
      dispatch(actions.optionsVisible(false))
    },
  }),
)(Settings)
