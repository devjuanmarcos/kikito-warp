#import <AppKit/AppKit.h>

/// Implemented by views that take the keyboard away from the host view of a Warp window.
@protocol WarpKeyboardOwner
/// Whether `event` is a shortcut of the app, which the focused view must not see.
- (BOOL)leavesKeyToApp:(NSEvent *)event;
@end
