// SPDX-License-Identifier: GPL-3.0-or-later
#import <AppKit/AppKit.h>
#import <QuickLookThumbnailing/QuickLookThumbnailing.h>

extern size_t moth_thumbnail(const char *, unsigned char *, size_t);

@interface MothThumbnailProvider : QLThumbnailProvider
@end

@implementation MothThumbnailProvider
- (void)provideThumbnailForFileRequest:(QLFileThumbnailRequest *)request
                     completionHandler:(void (^)(QLThumbnailReply *, NSError *))handler {
    NSMutableData *data = [NSMutableData dataWithLength:1024 * 1024];
    data.length = moth_thumbnail(request.fileURL.fileSystemRepresentation, data.mutableBytes, data.length);
    NSImage *image = [[NSImage alloc] initWithData:data];
    if (!image || image.size.width <= 0 || image.size.height <= 0) {
        handler(nil, [NSError errorWithDomain:NSCocoaErrorDomain code:NSFileReadCorruptFileError userInfo:nil]);
        return;
    }
    CGFloat scale = MIN(request.maximumSize.width / image.size.width,
                        request.maximumSize.height / image.size.height);
    CGSize size = CGSizeMake(image.size.width * scale, image.size.height * scale);
    handler([QLThumbnailReply replyWithContextSize:size currentContextDrawingBlock:^BOOL{
        [image drawInRect:(NSRect){NSZeroPoint, size}];
        return YES;
    }], nil);
}
@end
