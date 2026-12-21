//! Capture One loads this bundle into a host providing the CaptureOnePlugins classes.
//! Declare only the Open With selectors used here. No SDK binaries are bundled.
#import <Foundation/Foundation.h>

@interface COPluginBase : NSObject
@end
@interface COPluginAction : NSObject
- (instancetype)initWithDisplayName:(NSString *)name;
@property(nonatomic, copy) NSString *identifier;
@end
@interface COFileHandlingPluginTask : NSObject
- (instancetype)initWithAction:(COPluginAction *)action files:(NSArray<NSString *> *)paths;
@property(nonatomic, readonly) NSArray<NSString *> *files;
@end
@interface COPluginActionOpenWithResult : NSObject
- (instancetype)initWithStatus:(BOOL)success;
@property(nonatomic) BOOL suppressNotification;
@end

@protocol COFileHandling <NSObject>
- (NSArray *)tasksForAction:(COPluginAction *)action forFiles:(NSArray *)files error:(NSError **)error;
@end
@protocol COOpenWithPlugin <COFileHandling>
- (NSArray *)openWithActionsWithFileInfo:(NSDictionary *)info pluginRole:(NSUInteger)role error:(NSError **)error;
- (COPluginActionOpenWithResult *)startOpenWithTask:(COFileHandlingPluginTask *)task
    error:(NSError **)error progress:(void (^)(id, NSUInteger, NSUInteger, NSString *))progress;
@end

/// A stateless bridge. The companion owns review, sign-in and publication.
@interface CommonsUploader : COPluginBase <COOpenWithPlugin>
@end

@implementation CommonsUploader
- (NSArray *)openWithActionsWithFileInfo:(NSDictionary *)info pluginRole:(NSUInteger)role error:(NSError **)error {
    COPluginAction *action = [[COPluginAction alloc] initWithDisplayName:@"Upload to Wikimedia Commons"];
    action.identifier = @"org.vitaly.commons.review";
    return @[action];
}

- (NSArray *)tasksForAction:(COPluginAction *)action forFiles:(NSArray *)files error:(NSError **)error {
    if (!files.count) return @[];
    return @[[[COFileHandlingPluginTask alloc] initWithAction:action files:files]];
}

- (COPluginActionOpenWithResult *)startOpenWithTask:(COFileHandlingPluginTask *)task
    error:(NSError **)error progress:(void (^)(id, NSUInteger, NSUInteger, NSString *))progress {
    NSBundle *bundle = [NSBundle bundleForClass:self.class];
    NSTask *child = [NSTask new];
    child.executableURL = [[bundle.executableURL URLByDeletingLastPathComponent]
        URLByAppendingPathComponent:@"commons-uploader"];
    child.arguments = task.files;
    if (![child launchAndReturnError:error]) return nil;
    COPluginActionOpenWithResult *result = [[COPluginActionOpenWithResult alloc] initWithStatus:YES];
    result.suppressNotification = YES;
    return result;
}
@end
