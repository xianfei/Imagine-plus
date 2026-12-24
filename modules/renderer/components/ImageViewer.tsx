/* eslint-disable jsx-a11y/no-static-element-interactions */
import React, { PureComponent } from 'react'
import classnames from 'classnames'
import { ReactCompareSlider, ReactCompareSliderImage } from 'react-compare-slider'
import { getWheelFromEvent, eventOffset } from '../utils/dom-event'
import { coop } from '../../common/utils'
import __ from '../../locales'
import RadioGroup from './RadioGroup'
import Icon from './Icon'

import './ImageViewer.less'

interface ImageViewerProps {
  src?: string
  beforeSrc?: string
  afterSrc?: string
  compareMode?: boolean
  loading?: string
  error?: string
  material?: string
  hideMaterialList?: boolean
  hideZoomControl?: boolean
  onMaterialChange?(material: string): void
  onZoomChange?(zoom: number): void
  onImageDimensions?(width: number, height: number): void
}

interface ImageViewerState {
  imageNaturalWidth: number
  imageNaturalHeight: number
  zoom: number
  x: number
  y: number
  material: string
  imageError: boolean
}

export const ZOOM_MIN = 1 / 8
export const ZOOM_MAX = 16

const zoomCoop = coop(ZOOM_MIN, ZOOM_MAX)

const roundZoom = (zoom: number) => 2 ** Math.round(Math.log2(zoom))

const floorZoom = (zoom: number) => 2 ** Math.floor(Math.log2(zoom))

const isModernAppearance = () => (
  typeof document !== 'undefined' && Boolean(document.documentElement.dataset.appearance)
)

export const VIEWER_MATERIALS = [
  'gradient',
  'transparent',
  'white',
  'black',
  'red',
  'blue',
  'yellow',
]

export default class ImageViewer extends PureComponent<ImageViewerProps, ImageViewerState> {
  private image: HTMLImageElement | null = null

  private backdrop: HTMLDivElement | null = null

  private prevScreenX = 0

  private prevScreenY = 0

  private dragging = false

  constructor(props: ImageViewerProps) {
    super(props)

    this.state = {
      imageNaturalWidth: 0,
      imageNaturalHeight: 0,
      zoom: 1,
      x: 0,
      y: 0,
      material: props.material || VIEWER_MATERIALS[0],
      imageError: false,
    }
  }

  componentDidMount() {
    this.backdrop?.addEventListener('wheel', this.handleWheel, { passive: false })
    document.addEventListener('mousemove', this.handleMouseMove)
    document.addEventListener('mouseup', this.handleMouseUp)
    this.props.onZoomChange?.(this.state.zoom)
  }

  componentDidUpdate(prev: ImageViewerProps, prevState: ImageViewerState) {
    if (this.state.imageError && (prev.beforeSrc !== this.props.beforeSrc
      || prev.afterSrc !== this.props.afterSrc || prev.src !== this.props.src)) {
      this.setState({ imageError: false })
    }
    if (prevState.zoom !== this.state.zoom) {
      this.props.onZoomChange?.(this.state.zoom)
    }
  }

  componentWillUnmount() {
    this.backdrop?.removeEventListener('wheel', this.handleWheel)
    document.removeEventListener('mousemove', this.handleMouseMove)
    document.removeEventListener('mouseup', this.handleMouseUp)
  }

  private initialZoom() {
    if (!this.image || !this.backdrop) {
      return 1
    }

    const { naturalWidth, naturalHeight } = this.image
    const { clientWidth, clientHeight } = this.backdrop
    if (!naturalWidth || !naturalHeight || !clientWidth || !clientHeight) {
      return 1
    }

    if (isModernAppearance()) {
      const usableW = Math.max(clientWidth - 72, 120)
      const usableH = Math.max(clientHeight - 208, 120)
      return zoomCoop(Math.min(usableW / naturalWidth, usableH / naturalHeight, 1))
    }

    return floorZoom(Math.min(clientWidth / naturalWidth, clientHeight / naturalHeight) * 0.9)
  }

  handleImageLoad = () => {
    if (!this.image) {
      return
    }

    const { naturalWidth, naturalHeight } = this.image
    const isFirstLoad = !this.state.imageNaturalWidth
    const nextZoom = isFirstLoad ? this.initialZoom() : undefined

    this.setState((state) => ({
      imageError: false,
      imageNaturalWidth: naturalWidth,
      imageNaturalHeight: naturalHeight,
      zoom: nextZoom ?? state.zoom,
    }))

    if (naturalWidth > 0 && naturalHeight > 0) {
      this.props.onImageDimensions?.(naturalWidth, naturalHeight)
    }
  }

  handleImageError = () => {
    this.setState({
      imageError: true,
    })
  }

  handleMouseDown = (e: React.MouseEvent<HTMLDivElement>) => {
    if (e.button !== 0) return
    const target = e.target as HTMLElement | null
    if (target?.closest?.('[data-rcs="handle-container"]')) return
    e.preventDefault()
    this.dragging = true
    this.prevScreenX = e.screenX
    this.prevScreenY = e.screenY
  }

  handleMouseMove = (e: MouseEvent) => {
    if (!this.dragging) return

    const { screenX, screenY } = e
    this.setState((state) => ({
      x: state.x + screenX - this.prevScreenX,
      y: state.y + screenY - this.prevScreenY,
    }))

    this.prevScreenX = screenX
    this.prevScreenY = screenY
  }

  handleMouseUp = () => {
    this.dragging = false
  }

  handleWheel = (e: WheelEvent) => {
    if (!this.backdrop) return
    e.preventDefault()

    const wheelData = getWheelFromEvent(e)
    const { state } = this

    if (wheelData.type === 'zoom') {
      const target = this.backdrop
      const mousePosition = eventOffset(e, target)

      const zoom = zoomCoop(state.zoom * wheelData.zoom)
      const mouseX = mousePosition.x - target.clientWidth / 2
      const x = mouseX - ((mouseX - state.x) / state.zoom) * zoom
      const mouseY = mousePosition.y - target.clientHeight / 2
      const y = mouseY - ((mouseY - state.y) / state.zoom) * zoom

      this.setState({
        x, y, zoom,
      })
    } else {
      this.setState({
        x: state.x - wheelData.x,
        y: state.y - wheelData.y,
      })
    }
  }

  zoomIn = () => {
    this.setState((state) => ({
      zoom: zoomCoop(isModernAppearance() ? state.zoom * 2 : roundZoom(state.zoom * 2)),
      x: 0,
      y: 0,
    }))
  }

  zoomOut = () => {
    this.setState((state) => ({
      zoom: zoomCoop(isModernAppearance() ? state.zoom / 2 : roundZoom(state.zoom / 2)),
      x: 0,
      y: 0,
    }))
  }

  fitToView = () => {
    this.setState({
      x: 0,
      y: 0,
      zoom: this.initialZoom(),
    })
  }

  setActualSize = () => {
    this.setState({
      x: 0,
      y: 0,
      zoom: 1,
    })
  }

  handleZoomOut = (e: React.MouseEvent<HTMLElement>) => {
    e.stopPropagation()
    this.zoomIn()
  }

  handleZoomIn = (e: React.MouseEvent<HTMLElement>) => {
    e.stopPropagation()
    this.zoomOut()
  }

  handleFocusCenter = (e: React.MouseEvent<HTMLElement>) => {
    e.stopPropagation()
    this.fitToView()
  }

  handleActualSize = (e: React.MouseEvent<HTMLElement>) => {
    e.stopPropagation()
    this.setActualSize()
  }

  handleMaterialChange = (value: string) => {
    if (this.props.onMaterialChange) {
      this.props.onMaterialChange(value)
    } else {
      this.setState({
        material: value,
      })
    }
  }

  renderMaterialItem(material: string) {
    return <div className={classnames('material-cube', `-${material}`)} />
  }

  renderContent() {
    const {
      zoom,
      x,
      y,
      imageError,
      imageNaturalWidth,
      imageNaturalHeight,
    } = this.state

    const {
      compareMode, beforeSrc, afterSrc, src, loading, error,
    } = this.props

    if (error || imageError) {
      return <div role="alert" className="image-fail">{error || __('preview_failed')}</div>
    }
    if (loading) {
      return <div className="image-loading" role="status">{loading}</div>
    }

    const pixelated = zoom >= 2

    if (compareMode && beforeSrc && afterSrc) {
      const hasDimensions = imageNaturalWidth > 0 && imageNaturalHeight > 0
      const fallbackScale = zoom * ((this.image?.naturalHeight || window.innerHeight) / window.innerHeight)
      const stageStyle: React.CSSProperties = hasDimensions
        ? {
          width: imageNaturalWidth * zoom,
          height: imageNaturalHeight * zoom,
          transform: `translate(${x}px, ${y}px)`,
          flexShrink: 0,
        }
        : {
          transform: `translate(${x}px, ${y}px) scale(${fallbackScale})`,
        }

      return (
        <div
          className={classnames('compare-stage', { '-pixelated': pixelated })}
          style={stageStyle}
        >
          <ReactCompareSlider
            itemOne={(
              <ReactCompareSliderImage
                src={beforeSrc}
                onError={this.handleImageError}
                alt="Before optimization"
                style={{ objectFit: 'contain' }}
              />
            )}
            itemTwo={(
              <ReactCompareSliderImage
                src={afterSrc}
                onError={this.handleImageError}
                alt="After optimization"
                style={{ objectFit: 'contain' }}
              />
            )}
            onlyHandleDraggable
            style={{ width: '100%', height: '100%' }}
          />
          <img
            className="image -transition"
            src={src}
            alt=""
            onLoad={this.handleImageLoad}
            onError={this.handleImageError}
            ref={(el) => { this.image = el }}
            style={{
              display: 'none',
            }}
          />
        </div>

      )
    }

    if (src) {
      return (
        <img
          className={classnames('image -transition', { '-pixelated': pixelated })}
          src={src}
          alt=""
          onLoad={this.handleImageLoad}
          onError={this.handleImageError}
          ref={(el) => { this.image = el }}
          style={{
            transform: `translate(${x}px, ${y}px) scale(${zoom})`,
          }}
        />
      )
    }
    this.image = null

    return null
  }

  render() {
    const {
      zoom,
    } = this.state
    const material = this.props.material ?? this.state.material

    return (
      <div
        className="backdrop"
        ref={(el) => { this.backdrop = el }}
      >
        <div className={classnames('material-wall', `-${material}`)} />
        <div
          className="image-wrapper"
          onMouseDown={this.handleMouseDown}
        >
          {
            this.renderContent()
          }
        </div>

        {!this.props.hideZoomControl && (
          <div className="zoom-control">
            <button
              type="button"
              className="paper"
              onClick={this.handleFocusCenter}
            >
              <Icon name="focus" />
            </button>
            <button
              type="button"
              className="paper"
              onClick={this.handleZoomOut}
              disabled={zoom >= ZOOM_MAX}
            >
              +
            </button>
            <button
              type="button"
              className="paper"
              onClick={this.handleZoomIn}
              disabled={zoom <= ZOOM_MIN}
            >
              -
            </button>
            <button
              type="button"
              className="zoom-actual-btn"
              onClick={this.handleActualSize}
            >
              1:1
            </button>
          </div>
        )}

        {!this.props.hideMaterialList && (
          <RadioGroup
            className="material-list"
            data={VIEWER_MATERIALS}
            value={material}
            renderItem={this.renderMaterialItem}
            onChange={this.handleMaterialChange}
          />
        )}
      </div>
    )
  }
}
