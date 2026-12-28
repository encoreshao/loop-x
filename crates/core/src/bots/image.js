// <image> <target> <type> <most pixels>: writes it upright and small, without its metadata.
ObjC.import('Foundation');
ObjC.import('ImageIO');
ObjC.import('CoreGraphics');
function run(argv) {
  const source = $.CGImageSourceCreateWithURL($.NSURL.fileURLWithPath(argv[0]), $());
  const image = $.CGImageSourceCreateThumbnailAtIndex(source, 0, $({
    kCGImageSourceCreateThumbnailFromImageAlways: true,
    kCGImageSourceCreateThumbnailWithTransform: true,
    kCGImageSourceThumbnailMaxPixelSize: Number(argv[3]),
  }));
  const target = $.CGImageDestinationCreateWithURL($.NSURL.fileURLWithPath(argv[1]), $(argv[2]), 1, $());
  $.CGImageDestinationAddImage(target, image, $({ kCGImageDestinationLossyCompressionQuality: 0.85 }));
  return $.CGImageDestinationFinalize(target) ? 'OK' : 'BROKEN';
}
