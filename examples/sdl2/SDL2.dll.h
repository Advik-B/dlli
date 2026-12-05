/* Declarations for SDL2.dll: enough of SDL 2 for a window that draws.
   Copy this to decls\SDL2.dll.h beside dlli.exe. The comments are SDL's
   own and show up on hover and in completion. */

typedef unsigned char Uint8;
typedef unsigned int Uint32;

#define SDL_INIT_TIMER          0x00000001u
#define SDL_INIT_AUDIO          0x00000010u
#define SDL_INIT_VIDEO          0x00000020u  /**< SDL_INIT_VIDEO implies SDL_INIT_EVENTS */
#define SDL_INIT_EVENTS         0x00004000u

#define SDL_WINDOWPOS_CENTERED  0x2FFF0000u

typedef enum
{
    SDL_WINDOW_FULLSCREEN = 0x00000001,         /**< fullscreen window */
    SDL_WINDOW_OPENGL = 0x00000002,             /**< window usable with OpenGL context */
    SDL_WINDOW_SHOWN = 0x00000004,              /**< window is visible */
    SDL_WINDOW_HIDDEN = 0x00000008,             /**< window is not visible */
    SDL_WINDOW_BORDERLESS = 0x00000010,         /**< no window decoration */
    SDL_WINDOW_RESIZABLE = 0x00000020           /**< window can be resized */
} SDL_WindowFlags;

typedef enum
{
    SDL_RENDERER_SOFTWARE = 0x00000001,         /**< The renderer is a software fallback */
    SDL_RENDERER_ACCELERATED = 0x00000002,      /**< The renderer uses hardware acceleration */
    SDL_RENDERER_PRESENTVSYNC = 0x00000004      /**< Present is synchronized with the refresh rate */
} SDL_RendererFlags;

/** The types of events that can be delivered. */
typedef enum
{
    SDL_QUIT           = 0x100, /**< User-requested quit */
    SDL_WINDOWEVENT    = 0x200, /**< Window state change */
    SDL_KEYDOWN        = 0x300, /**< Key pressed */
    SDL_KEYUP,                  /**< Key released */
    SDL_MOUSEMOTION    = 0x400  /**< Mouse moved */
} SDL_EventType;

typedef struct SDL_Window SDL_Window;
typedef struct SDL_Renderer SDL_Renderer;

/**
 * A rectangle, with the origin at the upper left (integer).
 */
typedef struct SDL_Rect
{
    int x, y;
    int w, h;
} SDL_Rect;

/**
 * General event structure: `type` says which member is filled in.
 */
typedef union SDL_Event
{
    Uint32 type;            /**< Event type, shared with all events */
    Uint8 padding[56];
} SDL_Event;

/**
 * Initialize the SDL library.
 *
 * \param flags subsystem initialization flags
 * \returns 0 on success or a negative error code on failure; call
 *          SDL_GetError() for more information.
 *
 * \since This function is available since SDL 2.0.0.
 */
int __cdecl SDL_Init(Uint32 flags);

/**
 * Clean up all initialized subsystems.
 *
 * \since This function is available since SDL 2.0.0.
 */
void __cdecl SDL_Quit(void);

/**
 * Retrieve a message about the last error that occurred on the current
 * thread.
 *
 * \returns a message with information about the specific error that occurred,
 *          or an empty string if there hasn't been an error message set since
 *          the last call to SDL_ClearError().
 */
const char* __cdecl SDL_GetError(void);

/**
 * Create a window with the specified position, dimensions, and flags.
 *
 * \param title the title of the window, in UTF-8 encoding
 * \param x the x position of the window, `SDL_WINDOWPOS_CENTERED`, or
 *          `SDL_WINDOWPOS_UNDEFINED`
 * \param y the y position of the window, `SDL_WINDOWPOS_CENTERED`, or
 *          `SDL_WINDOWPOS_UNDEFINED`
 * \param w the width of the window, in screen coordinates
 * \param h the height of the window, in screen coordinates
 * \param flags 0, or one or more SDL_WindowFlags OR'd together
 * \returns the window that was created or NULL on failure; call
 *          SDL_GetError() for more information.
 */
SDL_Window* __cdecl SDL_CreateWindow(const char* title, int x, int y, int w, int h, Uint32 flags);

/**
 * Destroy a window.
 *
 * \param window the window to destroy
 */
void __cdecl SDL_DestroyWindow(SDL_Window* window);

/**
 * Get the size of a window's client area.
 *
 * \param window the window to query the width and height from
 * \param w a pointer filled in with the width of the window, may be NULL
 * \param h a pointer filled in with the height of the window, may be NULL
 */
void __cdecl SDL_GetWindowSize(SDL_Window* window, int* w, int* h);

/**
 * Create a 2D rendering context for a window.
 *
 * \param window the window where rendering is displayed
 * \param index the index of the rendering driver to initialize, or -1 to
 *              initialize the first one supporting the requested flags
 * \param flags 0, or one or more SDL_RendererFlags OR'd together
 * \returns a valid rendering context or NULL if there was an error
 */
SDL_Renderer* __cdecl SDL_CreateRenderer(SDL_Window* window, int index, Uint32 flags);

/**
 * Destroy the rendering context for a window and free associated textures.
 *
 * \param renderer the rendering context
 */
void __cdecl SDL_DestroyRenderer(SDL_Renderer* renderer);

/**
 * Set the color used for drawing operations (Rect, Line and Clear).
 *
 * \param renderer the rendering context
 * \param r the red value used to draw on the rendering target
 * \param g the green value used to draw on the rendering target
 * \param b the blue value used to draw on the rendering target
 * \param a the alpha value used to draw on the rendering target
 * \returns 0 on success or a negative error code on failure
 */
int __cdecl SDL_SetRenderDrawColor(SDL_Renderer* renderer, Uint8 r, Uint8 g, Uint8 b, Uint8 a);

/**
 * Clear the current rendering target with the drawing color.
 *
 * \param renderer the rendering context
 * \returns 0 on success or a negative error code on failure
 */
int __cdecl SDL_RenderClear(SDL_Renderer* renderer);

/**
 * Fill a rectangle on the current rendering target with the drawing color.
 *
 * \param renderer the rendering context
 * \param rect the SDL_Rect structure representing the rectangle to fill, or
 *             NULL for the entire rendering target
 * \returns 0 on success or a negative error code on failure
 */
int __cdecl SDL_RenderFillRect(SDL_Renderer* renderer, const SDL_Rect* rect);

/**
 * Update the screen with any rendering performed since the previous call.
 *
 * \param renderer the rendering context
 */
void __cdecl SDL_RenderPresent(SDL_Renderer* renderer);

/**
 * Poll for currently pending events.
 *
 * \param event the SDL_Event structure to be filled with the next event from
 *              the queue, or NULL
 * \returns 1 if there is a pending event or 0 if there are none available.
 */
int __cdecl SDL_PollEvent(SDL_Event* event);

/**
 * Wait a specified number of milliseconds before returning.
 *
 * \param ms the number of milliseconds to delay
 */
void __cdecl SDL_Delay(Uint32 ms);

/**
 * Get the number of milliseconds since SDL library initialization.
 *
 * \returns an unsigned 32-bit value representing the number of milliseconds
 *          since the SDL library initialized.
 */
Uint32 __cdecl SDL_GetTicks(void);
