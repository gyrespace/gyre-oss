/** The width and height of the picture sent to the API, in pixels. */
const SIDE_PX = 256;

/** The most the API accepts, with room to spare. */
const MAX_UPLOAD_BYTES = 200 * 1024;

/** The largest file worth trying to read in the browser. */
const MAX_FILE_BYTES = 25 * 1024 * 1024;

const ACCEPTED_TYPES = ['image/png', 'image/jpeg', 'image/webp'];

function encode(
  canvas: HTMLCanvasElement,
  type: string,
  quality?: number
): Promise<Blob | null> {
  return new Promise((resolve) => canvas.toBlob(resolve, type, quality));
}

/**
 * Turn a chosen photo into the picture the API stores: a centred square of
 * 256 pixels. Done here so even a large phone photo uploads in a moment and
 * fits the API's limit. The API checks and re-encodes whatever arrives, so
 * this is for speed, not for safety.
 *
 * The browser turns a photo taken sideways upright while decoding it, and
 * the new picture keeps none of the photo's metadata.
 */
export async function shrinkPicture(file: File): Promise<Blob> {
  if (!ACCEPTED_TYPES.includes(file.type)) {
    throw new Error('Choose a PNG, JPEG or WebP picture.');
  }

  if (file.size > MAX_FILE_BYTES) {
    throw new Error('That picture is too large. Choose one under 25 MB.');
  }

  const bitmap = await createImageBitmap(file).catch(() => {
    throw new Error('That picture could not be read. Try another one.');
  });

  const side = Math.min(bitmap.width, bitmap.height);
  const canvas = document.createElement('canvas');
  canvas.width = SIDE_PX;
  canvas.height = SIDE_PX;

  const context = canvas.getContext('2d');

  if (!context) {
    bitmap.close();
    throw new Error('This browser cannot prepare the picture.');
  }

  context.imageSmoothingQuality = 'high';
  context.drawImage(
    bitmap,
    (bitmap.width - side) / 2,
    (bitmap.height - side) / 2,
    side,
    side,
    0,
    0,
    SIDE_PX,
    SIDE_PX
  );
  bitmap.close();

  // WebP keeps transparency and is small. A browser that cannot write it
  // hands back PNG instead; JPEG is the last resort for a PNG too large.
  const webp = await encode(canvas, 'image/webp', 0.9);

  if (webp && webp.type === 'image/webp' && webp.size <= MAX_UPLOAD_BYTES) {
    return webp;
  }

  const png = await encode(canvas, 'image/png');

  if (png && png.size <= MAX_UPLOAD_BYTES) {
    return png;
  }

  const jpeg = await encode(canvas, 'image/jpeg', 0.85);

  if (jpeg) {
    return jpeg;
  }

  throw new Error('This browser cannot prepare the picture.');
}
