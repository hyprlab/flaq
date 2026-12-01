/* A decoder behind four calls, so the Rust side needs none of libvpx's
 * structures: open, decode a frame's bytes, take its pictures, close. */

#include <stdlib.h>

#include "vpx/vp8dx.h"
#include "vpx/vpx_decoder.h"

typedef struct {
  vpx_codec_ctx_t ctx;
  vpx_codec_iter_t iter;
} flaq_vpx;

flaq_vpx *flaq_vpx_open(int vp9, unsigned int threads) {
  vpx_codec_dec_cfg_t cfg = { 0 };
  flaq_vpx *d = calloc(1, sizeof *d);
  if (!d) return NULL;
  cfg.threads = threads;
  if (vpx_codec_dec_init(&d->ctx, vp9 ? vpx_codec_vp9_dx() : vpx_codec_vp8_dx(), &cfg, 0)) {
    free(d);
    return NULL;
  }
  return d;
}

int flaq_vpx_decode(flaq_vpx *d, const unsigned char *data, unsigned int size) {
  d->iter = NULL;
  return vpx_codec_decode(&d->ctx, data, size, NULL, 0) == VPX_CODEC_OK ? 0 : -1;
}

/* The next picture the last decode made, as 8-bit 4:2:0 planes; 0 when
 * there is none left, or it is in another format. */
int flaq_vpx_next(flaq_vpx *d, const unsigned char **planes, int *strides, unsigned int *size) {
  vpx_image_t *img = vpx_codec_get_frame(&d->ctx, &d->iter);
  int swap;
  if (!img || (img->fmt != VPX_IMG_FMT_I420 && img->fmt != VPX_IMG_FMT_YV12)) return 0;
  swap = img->fmt == VPX_IMG_FMT_YV12;
  planes[0] = img->planes[VPX_PLANE_Y];
  planes[1] = img->planes[swap ? VPX_PLANE_V : VPX_PLANE_U];
  planes[2] = img->planes[swap ? VPX_PLANE_U : VPX_PLANE_V];
  strides[0] = img->stride[VPX_PLANE_Y];
  strides[1] = img->stride[swap ? VPX_PLANE_V : VPX_PLANE_U];
  strides[2] = img->stride[swap ? VPX_PLANE_U : VPX_PLANE_V];
  size[0] = img->d_w;
  size[1] = img->d_h;
  return 1;
}

void flaq_vpx_close(flaq_vpx *d) {
  if (!d) return;
  vpx_codec_destroy(&d->ctx);
  free(d);
}
