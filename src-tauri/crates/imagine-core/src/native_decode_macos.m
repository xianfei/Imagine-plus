#import <CoreGraphics/CoreGraphics.h>
#import <CoreImage/CoreImage.h>
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#include <dlfcn.h>
#include <math.h>
#import <objc/message.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    uint32_t width;
    uint32_t height;
    uint16_t *rgba_f16;
    size_t rgba_f16_len;
    uint8_t *exif_jpeg;
    size_t exif_jpeg_len;
    char *error_msg;
} ImagineMacRawDecodeResult;

static char *copy_error_string(NSString *msg) {
    const char *utf8 = msg.UTF8String;
    if (!utf8) {
        utf8 = "Unknown macOS RAW decode error";
    }
    return strdup(utf8);
}

static CIContext *shared_raw_ci_context(void) {
    static CIContext *context = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        CGColorSpaceRef workingCS = CGColorSpaceCreateWithName(kCGColorSpaceExtendedLinearITUR_2020);
        NSMutableDictionary *opts = [NSMutableDictionary dictionaryWithObjectsAndKeys:
                                         @(kCIFormatRGBAh), kCIContextWorkingFormat,
                                         @NO, kCIContextCacheIntermediates,
                                         nil];
        if (workingCS != NULL) {
            opts[kCIContextWorkingColorSpace] = (__bridge id)workingCS;
        }
        context = [CIContext contextWithOptions:opts];
        if (workingCS != NULL) {
            CGColorSpaceRelease(workingCS);
        }
    });
    return context;
}

static void extract_upright_exif_jpeg(NSURL *url, ImagineMacRawDecodeResult *out) {
    CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
    if (source == NULL) {
        return;
    }

    CFDictionaryRef props = CGImageSourceCopyPropertiesAtIndex(source, 0, NULL);
    if (props == NULL) {
        CFRelease(source);
        return;
    }

    NSMutableDictionary *cleanProps = [(__bridge NSDictionary *)props mutableCopy];
    CFRelease(props);
    CFRelease(source);

    if (!cleanProps) {
        return;
    }

    // Pixels are already upright and resized/re-encoded independently; strip stale
    // geometry/color tags and normalize orientation to 1 so downstream encoders never
    // double-rotate.
    [cleanProps removeObjectForKey:(__bridge NSString *)kCGImagePropertyOrientation];
    [cleanProps removeObjectForKey:(__bridge NSString *)kCGImagePropertyPixelWidth];
    [cleanProps removeObjectForKey:(__bridge NSString *)kCGImagePropertyPixelHeight];
    [cleanProps removeObjectForKey:(__bridge NSString *)kCGImagePropertyColorModel];
    [cleanProps removeObjectForKey:(__bridge NSString *)kCGImagePropertyProfileName];
    cleanProps[(__bridge NSString *)kCGImagePropertyOrientation] = @(1);

    id tiffObj = cleanProps[(__bridge NSString *)kCGImagePropertyTIFFDictionary];
    if ([tiffObj isKindOfClass:[NSDictionary class]]) {
        NSMutableDictionary *cleanTiff = [(NSDictionary *)tiffObj mutableCopy];
        [cleanTiff removeObjectForKey:(__bridge NSString *)kCGImagePropertyTIFFOrientation];
        cleanTiff[(__bridge NSString *)kCGImagePropertyTIFFOrientation] = @(1);
        cleanProps[(__bridge NSString *)kCGImagePropertyTIFFDictionary] = cleanTiff;
    }

    uint8_t pixel[4] = {0, 0, 0, 255};
    CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    if (srgb == NULL) {
        return;
    }

    CGContextRef bitmap = CGBitmapContextCreate(
        pixel,
        1,
        1,
        8,
        4,
        srgb,
        (CGBitmapInfo)kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big
    );
    CGColorSpaceRelease(srgb);
    if (bitmap == NULL) {
        return;
    }

    CGImageRef dummyImage = CGBitmapContextCreateImage(bitmap);
    CGContextRelease(bitmap);
    if (dummyImage == NULL) {
        return;
    }

    CFMutableDataRef jpegData = CFDataCreateMutable(kCFAllocatorDefault, 0);
    if (jpegData == NULL) {
        CGImageRelease(dummyImage);
        return;
    }

    CGImageDestinationRef dest = CGImageDestinationCreateWithData(
        jpegData,
        CFSTR("public.jpeg"),
        1,
        NULL
    );
    if (dest != NULL) {
        CGImageDestinationAddImage(dest, dummyImage, (__bridge CFDictionaryRef)cleanProps);
        if (CGImageDestinationFinalize(dest)) {
            CFIndex len = CFDataGetLength(jpegData);
            if (len > 0) {
                uint8_t *copy = (uint8_t *)malloc((size_t)len);
                if (copy != NULL) {
                    memcpy(copy, CFDataGetBytePtr(jpegData), (size_t)len);
                    out->exif_jpeg = copy;
                    out->exif_jpeg_len = (size_t)len;
                }
            }
        }
        CFRelease(dest);
    }

    CFRelease(jpegData);
    CGImageRelease(dummyImage);
}

int imagine_decode_raw_macos(const char *path, ImagineMacRawDecodeResult *out) {
    if (out == NULL) {
        return 1;
    }
    memset(out, 0, sizeof(*out));

    if (path == NULL) {
        out->error_msg = copy_error_string(@"RAW path is null");
        return 1;
    }

    @autoreleasepool {
        NSString *nsPath = [NSString stringWithUTF8String:path];
        if (!nsPath) {
            out->error_msg = copy_error_string(@"RAW path is not valid UTF-8");
            return 1;
        }
        NSURL *url = [NSURL fileURLWithPath:nsPath];
        CIImage *outputImage = nil;

        // Use runtime lookup instead of @available(...) so Clang does not emit
        // ___isPlatformVersionAtLeast (unavailable when Rust links with -nodefaultlibs)
        // or weak-link macOS 12+/14+ symbols against a 10.15/11.0 deployment target.
        Class rawFilterClass = NSClassFromString(@"CIRAWFilter");
        SEL factorySel = @selector(filterWithImageURL:);
        if (rawFilterClass != Nil && [rawFilterClass respondsToSelector:factorySel]) {
            id rawFilter = ((id (*)(Class, SEL, NSURL *))objc_msgSend)(rawFilterClass, factorySel, url);
            if (rawFilter != nil) {
                SEL gamutSel = @selector(setGamutMappingEnabled:);
                if ([rawFilter respondsToSelector:gamutSel]) {
                    ((void (*)(id, SEL, BOOL))objc_msgSend)(rawFilter, gamutSel, YES);
                }
                SEL edrSel = @selector(setExtendedDynamicRangeAmount:);
                if ([rawFilter respondsToSelector:edrSel]) {
                    ((void (*)(id, SEL, float))objc_msgSend)(rawFilter, edrSel, 1.0f);
                }
                if ([rawFilter isKindOfClass:[CIFilter class]]) {
                    outputImage = ((CIFilter *)rawFilter).outputImage;
                }
            }
        }

        // Fallback via ImageIO float/HDR decode if CIRAWFilter returned nil
        if (outputImage == nil) {
            CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
            if (source != NULL) {
                NSMutableDictionary *decodeOpts = [NSMutableDictionary dictionaryWithObject:@YES
                                                                                   forKey:(__bridge NSString *)kCGImageSourceShouldAllowFloat];
                const CFStringRef *decodeRequestSym =
                    (const CFStringRef *)dlsym(RTLD_DEFAULT, "kCGImageSourceDecodeRequest");
                const CFStringRef *decodeToHDRSym =
                    (const CFStringRef *)dlsym(RTLD_DEFAULT, "kCGImageSourceDecodeToHDR");
                if (decodeRequestSym != NULL && *decodeRequestSym != NULL &&
                    decodeToHDRSym != NULL && *decodeToHDRSym != NULL) {
                    decodeOpts[(__bridge NSString *)(*decodeRequestSym)] = (__bridge id)(*decodeToHDRSym);
                }
                CGImageRef cg = CGImageSourceCreateImageAtIndex(
                    source,
                    0,
                    (__bridge CFDictionaryRef)decodeOpts
                );
                if (cg != NULL) {
                    outputImage = [CIImage imageWithCGImage:cg];
                    CFDictionaryRef props = CGImageSourceCopyPropertiesAtIndex(source, 0, NULL);
                    if (props != NULL) {
                        id orientationVal =
                            ((__bridge NSDictionary *)props)[(__bridge NSString *)kCGImagePropertyOrientation];
                        if ([orientationVal isKindOfClass:[NSNumber class]]) {
                            int orient = [orientationVal intValue];
                            if (orient >= 1 && orient <= 8 && orient != 1) {
                                outputImage = [outputImage imageByApplyingOrientation:orient];
                            }
                        }
                        CFRelease(props);
                    }
                    CGImageRelease(cg);
                }
                CFRelease(source);
            }
        }

        if (outputImage == nil) {
            out->error_msg = copy_error_string(@"Core Image / ImageIO failed to decode RAW image");
            return 1;
        }

        CGRect extent = outputImage.extent;
        if (CGRectIsEmpty(extent) || CGRectIsInfinite(extent)) {
            out->error_msg = copy_error_string(@"Decoded RAW image has invalid extent");
            return 1;
        }

        double w = floor(extent.size.width + 0.5);
        double h = floor(extent.size.height + 0.5);
        if (!isfinite(w) || !isfinite(h) || w < 1.0 || h < 1.0 || w > 65535.0 || h > 65535.0) {
            out->error_msg = copy_error_string(@"Decoded RAW image dimensions out of range");
            return 1;
        }
        uint32_t width = (uint32_t)w;
        uint32_t height = (uint32_t)h;

        CIContext *context = shared_raw_ci_context();
        if (context == nil) {
            out->error_msg = copy_error_string(@"Failed to create Core Image context");
            return 1;
        }

        CGColorSpaceRef outCS = CGColorSpaceCreateWithName(kCGColorSpaceExtendedLinearITUR_2020);
        if (outCS == NULL) {
            out->error_msg = copy_error_string(@"Failed to create Extended Linear BT.2020 color space");
            return 1;
        }

        CGImageRef cgImage = [context createCGImage:outputImage
                                           fromRect:extent
                                             format:kCIFormatRGBAh
                                         colorSpace:outCS];
        CGColorSpaceRelease(outCS);
        if (cgImage == NULL) {
            out->error_msg = copy_error_string(@"CIContext failed to render RGBAh CGImage");
            return 1;
        }

        size_t imgW = CGImageGetWidth(cgImage);
        size_t imgH = CGImageGetHeight(cgImage);
        size_t bpc = CGImageGetBitsPerComponent(cgImage);
        size_t bpp = CGImageGetBitsPerPixel(cgImage);
        if (imgW != width || imgH != height || bpc != 16 || bpp != 64) {
            CGImageRelease(cgImage);
            out->error_msg = copy_error_string(@"Unexpected RGBAh CGImage format from CIContext");
            return 1;
        }

        CGDataProviderRef provider = CGImageGetDataProvider(cgImage);
        CFDataRef pixelData = provider ? CGDataProviderCopyData(provider) : NULL;
        if (pixelData == NULL) {
            CGImageRelease(cgImage);
            out->error_msg = copy_error_string(@"Failed to copy pixel data from rendered CGImage");
            return 1;
        }

        size_t srcRowBytes = CGImageGetBytesPerRow(cgImage);
        size_t dstRowBytes = (size_t)width * 8;
        size_t totalBytes = dstRowBytes * (size_t)height;
        size_t srcLen = (size_t)CFDataGetLength(pixelData);
        if (srcRowBytes < dstRowBytes || srcLen < srcRowBytes * ((size_t)height - 1) + dstRowBytes) {
            CFRelease(pixelData);
            CGImageRelease(cgImage);
            out->error_msg = copy_error_string(@"Rendered CGImage buffer is smaller than expected");
            return 1;
        }

        uint16_t *buffer = (uint16_t *)malloc(totalBytes);
        if (buffer == NULL) {
            CFRelease(pixelData);
            CGImageRelease(cgImage);
            out->error_msg = copy_error_string(@"Out of memory allocating 16-bit float RAW buffer");
            return 1;
        }

        const uint8_t *srcPtr = CFDataGetBytePtr(pixelData);
        uint8_t *dstPtr = (uint8_t *)buffer;
        if (srcRowBytes == dstRowBytes) {
            memcpy(dstPtr, srcPtr, totalBytes);
        } else {
            for (size_t y = 0; y < (size_t)height; y++) {
                memcpy(dstPtr + y * dstRowBytes, srcPtr + y * srcRowBytes, dstRowBytes);
            }
        }

        CFRelease(pixelData);
        CGImageRelease(cgImage);

        out->width = width;
        out->height = height;
        out->rgba_f16 = buffer;
        out->rgba_f16_len = (size_t)width * (size_t)height * 4;

        extract_upright_exif_jpeg(url, out);
        return 0;
    }
}

void imagine_free_raw_decode_macos(ImagineMacRawDecodeResult *res) {
    if (res == NULL) {
        return;
    }
    if (res->rgba_f16 != NULL) {
        free(res->rgba_f16);
        res->rgba_f16 = NULL;
    }
    res->rgba_f16_len = 0;
    if (res->exif_jpeg != NULL) {
        free(res->exif_jpeg);
        res->exif_jpeg = NULL;
    }
    res->exif_jpeg_len = 0;
    if (res->error_msg != NULL) {
        free(res->error_msg);
        res->error_msg = NULL;
    }
    res->width = 0;
    res->height = 0;
}
