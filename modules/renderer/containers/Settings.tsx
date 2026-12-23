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
import TargetTypeSelect from '../components/TargetTypeSelect'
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
  const presetValue = PDF_DPI_PRESETS.includes(dpi) ? String(dpi) : 'custom'

  return (
    <section>
      <h2>{__('pdf_settings')}</h2>
      <p className="section-desc">{__('pdf_settings_desc')}</p>
      <div className="settings-row">
        <label className="row-label-wide" htmlFor="pdf-dpi-preset">{__('pdf_dpi')}</label>
        <Select
          id="pdf-dpi-preset"
          value={presetValue}
          onChange={(e) => {
            const val = e.target.value
            if (val !== 'custom') {
              onPreferencesChange({ pdfDpi: Number(val) })
            } else if (PDF_DPI_PRESETS.includes(dpi)) {
              onPreferencesChange({ pdfDpi: 200 })
            }
          }}
        >
          {PDF_DPI_PRESETS.map((p) => (
            <option key={p} value={String(p)}>{`${p} PPI`}</option>
          ))}
          <option value="custom">{__('pdf_dpi_custom')}</option>
        </Select>
        <input
          className="pdf-dpi-input"
          type="number"
          min={36}
          max={600}
          aria-label={__('pdf_dpi')}
          value={dpi}
          onChange={(e) => {
            const next = e.currentTarget.valueAsNumber
            if (Number.isFinite(next) && next >= 36 && next <= 600) {
              onPreferencesChange({ pdfDpi: Math.round(next) })
            }
          }}
        />
        <span className="pdf-dpi-unit">PPI</span>
      </div>
      <div className="settings-row">
        <label htmlFor="pdf-white-bg">
          <input
            id="pdf-white-bg"
            type="checkbox"
            checked={whiteBg}
            onChange={(e) => onPreferencesChange({ pdfWhiteBg: e.target.checked })}
          />
          <span>{__('pdf_white_bg')}</span>
        </label>
      </div>
    </section>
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

  return (
    <Modal className="settings-modal" visible={visible} onClose={onClose}>
      <div className="settings-page">
        {/* header shares the row with the modal back button (and keeps
            the window draggable while settings cover the action bar) */}
        <header
          data-tauri-drag-region="deep"
          className="settings-header"
          style={{ paddingLeft: navigator.platform.startsWith('Mac') ? '135px' : '55px' }}
        >
          <h1>{__('settings')}</h1>
          <button type="button" className="apply-button" onClick={handleApply}>
            <Icon name="doneall" />
            <span>{__('apply_existing')}</span>
          </button>
        </header>

        <section>
          <h2>{__('format_mapping')}</h2>
          <p className="section-desc">{__('format_mapping_desc')}</p>
          <div className="format-grid">
            {INPUT_EXTS.map(({ ext, label }) => (
              <div className="settings-row" key={ext}>
                <span className="row-label">{label}</span>
                <TargetTypeSelect
                  sourceExt={ext}
                  targetExt={optionsMap[ext]?.exportExt || ext}
                  onChange={(exportExt) => onOptionsChange(ext, {
                    ...optionsMap[ext],
                    exportExt,
                  })}
                />
              </div>
            ))}
          </div>
        </section>

        <section>
          <h2>{__('output_options')}</h2>
          <p className="section-desc">{__('output_options_desc')}</p>
          <div className="settings-row">
            <label htmlFor="quality-matrix-enabled">
              <input
                id="quality-matrix-enabled"
                type="checkbox"
                checked={preferences.matrixEnabled}
                onChange={(e) => onPreferencesChange({ matrixEnabled: e.target.checked })}
              />
              {__('quality_matrix')}
            </label>
          </div>
          {preferences.matrixEnabled ? (
            <QualityMatrixTable
              preferences={preferences}
              optionsMap={optionsMap}
              onPreferencesChange={onPreferencesChange}
            />
          ) : OUTPUT_EXTS.map(({ ext, label }) => (
            <div className="settings-row" key={ext}>
              <span className="row-label">{label}</span>
              <ImageOptions
                precision
                ext={ext}
                options={optionsMap[ext]}
                onChange={(options) => onOptionsChange(ext, options)}
              />
            </div>
          ))}
        </section>

        <PdfSettingsSection
          preferences={preferences}
          onPreferencesChange={onPreferencesChange}
        />

        <section>
          <h2>{__('general')}</h2>
          <div className="settings-row">
            <label htmlFor="show-output-total">
              <input
                id="show-output-total"
                type="checkbox"
                checked={preferences.showOutputTotal}
                onChange={(e) => onPreferencesChange({ showOutputTotal: e.target.checked })}
              />
              {__('show_output_total')}
            </label>
          </div>
          <div className="settings-row">
            <label>
              <input
                type="checkbox"
                defaultChecked={storeget('keepmeta', true)}
                onChange={(e) => storeset('keepmeta', e.target.checked)}
              />
              <span>{__('keep_metadata')}</span>
            </label>
          </div>
          <div className="settings-row">
            <label>
              <input
                type="checkbox"
                defaultChecked={storeget('progressive', true)}
                onChange={(e) => storeset('progressive', e.target.checked)}
              />
              <span>{__('progressive_enc')}</span>
            </label>
          </div>
          <div className="settings-row">
            <label htmlFor="keep-10bit">
              <input
                id="keep-10bit"
                type="checkbox"
                defaultChecked={storeget('keep10bit', true)}
                onChange={(e) => storeset('keep10bit', e.target.checked)}
              />
              <span>{__('keep_10bit')}</span>
            </label>
          </div>
          <div className="settings-row">
            <label htmlFor="hdr-mapping" className="row-label-wide">{__('hdr_mapping')}</label>
            <Select
              id="hdr-mapping"
              value={preferences.vividHdr ? 'vivid' : 'natural'}
              onChange={(e) => onPreferencesChange({ vividHdr: e.target.value === 'vivid' })}
            >
              <option value="natural">{__('hdr_natural')}</option>
              <option value="vivid">{__('hdr_vivid')}</option>
            </Select>
          </div>
          <div className="settings-row">
            <label htmlFor="hdr-preview">
              <input
                id="hdr-preview"
                type="checkbox"
                checked={preferences.hdrPreview ?? true}
                onChange={(e) => onPreferencesChange({ hdrPreview: e.target.checked })}
              />
              <span>{__('hdr_preview')}</span>
            </label>
          </div>
          <div className="settings-row">
            <label>
              <input
                type="checkbox"
                defaultChecked={storeget('checkupdate', true)}
                onChange={(e) => storeset('checkupdate', e.target.checked)}
              />
              <span>{__('check_update')}</span>
            </label>
          </div>
          <div className="settings-row">
            <span className="row-label">{__('language')}</span>
            <Select value={settings.language || 'auto'} onChange={handleLanguageChange}>
              <option value="auto">{__('language_auto')}</option>
              {LANGUAGES.map(({ code, label }) => (
                <option key={code} value={code}>{label}</option>
              ))}
            </Select>
          </div>
          <div className="settings-row">
            <span className="row-label">{__('concurrency')}</span>
            <Select
              value={String(settings.concurrency || 0)}
              onChange={handleConcurrencyChange}
            >
              <option value="0">{__('concurrency_auto', cpuCount)}</option>
              {Array.from({ length: Math.max(navigator.hardwareConcurrency || 2, 4) }, (_, i) => i + 1)
                .map((n) => <option key={n} value={String(n)}>{n}</option>)}
            </Select>
          </div>
        </section>

        <footer>
          <span
            className="app-version"
            onClick={() => imagineAPI.ipcSend('about' as never, 1 as never)}
          >
            Imagine v
            {pkg.version}
          </span>
        </footer>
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
