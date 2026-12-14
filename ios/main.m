#import <UIKit/UIKit.h>
#import <AVKit/AVKit.h>
#import <AVFoundation/AVFoundation.h>
#import <math.h>

// Rust owns the catalog, rendering, networking and navigation. These calls run on the main thread.
extern void kadr_start(void);
static NSString *answer;
static int answerKind;
static AVPlayerViewController *viewer;
static double savedPosition;
static int completion;
static id endObserver;

static UIViewController *root(void) {
    for (UIWindow *window in UIApplication.sharedApplication.windows)
        if (window.isKeyWindow) return window.rootViewController;
    return UIApplication.sharedApplication.windows.firstObject.rootViewController;
}
void kadr_prompt(int kind,const char *initial) {
    NSString *value=[NSString stringWithUTF8String:initial];
    dispatch_async(dispatch_get_main_queue(), ^{
        NSString *title=kind==1?@"Сервер":kind==2?@"Открыть ссылку":@"Поиск";
        NSString *hint=kind==1?@"Адрес LAN из окна сервера вместе с ключом":kind==2?@"Прямая ссылка на видео или HLS":@"Название или папка";
        UIAlertController *dialog=[UIAlertController alertControllerWithTitle:title message:hint preferredStyle:UIAlertControllerStyleAlert];
        [dialog addTextFieldWithConfigurationHandler:^(UITextField *field) {
            field.keyboardType=kind==3?UIKeyboardTypeDefault:UIKeyboardTypeURL;
            field.autocapitalizationType=UITextAutocapitalizationTypeNone;
            field.autocorrectionType=UITextAutocorrectionTypeNo;
            field.clearButtonMode=UITextFieldViewModeAlways;
            field.text=value;
        }];
        __weak UIAlertController *weakDialog=dialog;
        [dialog addAction:[UIAlertAction actionWithTitle:@"Отмена" style:UIAlertActionStyleCancel handler:nil]];
        [dialog addAction:[UIAlertAction actionWithTitle:kind==2?@"Смотреть":@"Готово" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a){
            answer=weakDialog.textFields.firstObject.text.copy ?: @"";
            answerKind=kind;
        }]];
        [root() presentViewController:dialog animated:YES completion:nil];
    });
}
const char *kadr_read(int *kind) {
    if(!answerKind)return NULL;
    *kind=answerKind; answerKind=0;
    return answer.UTF8String;
}
void kadr_play(const char *url,double start) {
    NSURL *source=[NSURL URLWithString:[NSString stringWithUTF8String:url]];
    completion=0;
    if(!source){completion=-1;return;}
    dispatch_async(dispatch_get_main_queue(), ^{
        AVAudioSession *audio=AVAudioSession.sharedInstance;
        [audio setCategory:AVAudioSessionCategoryPlayback error:nil];
        [audio setActive:YES error:nil];
        AVPlayer *player=[AVPlayer playerWithURL:source];
        viewer=[AVPlayerViewController new];
        viewer.modalPresentationStyle=UIModalPresentationFullScreen;
        viewer.player=player;
        viewer.allowsPictureInPicturePlayback=NO;
        endObserver=[NSNotificationCenter.defaultCenter addObserverForName:AVPlayerItemDidPlayToEndTimeNotification object:player.currentItem queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *event){
            [viewer dismissViewControllerAnimated:YES completion:nil];
        }];
        [root() presentViewController:viewer animated:YES completion:^{
            if(start>0)[player seekToTime:CMTimeMakeWithSeconds(start,600)];
            [player play];
        }];
    });
}
int kadr_position(double *position) {
    if(viewer && viewer.player.currentItem.status==AVPlayerItemStatusFailed && !viewer.isBeingDismissed)
        [viewer dismissViewControllerAnimated:YES completion:nil];
    if(viewer && !viewer.presentingViewController && !viewer.isBeingPresented){
        AVPlayer *p=viewer.player;
        [p pause];
        double t=CMTimeGetSeconds(p.currentTime),len=CMTimeGetSeconds(p.currentItem.duration);
        savedPosition=isfinite(t)&&(!isfinite(len)||t+0.5<len)?fmax(0,t):0;
        completion=p.currentItem.status==AVPlayerItemStatusFailed?-1:1;
        if(endObserver)[NSNotificationCenter.defaultCenter removeObserver:endObserver];
        endObserver=nil;
        viewer.player=nil;viewer=nil;
        [AVAudioSession.sharedInstance setActive:NO withOptions:AVAudioSessionSetActiveOptionNotifyOthersOnDeactivation error:nil];
    }
    *position=savedPosition;
    int result=completion;completion=0;return result;
}
int main(int argc,char **argv){@autoreleasepool{kadr_start();}return 0;}
