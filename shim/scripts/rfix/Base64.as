package rfix
{
   import flash.utils.ByteArray;

   public class Base64
   {
      private static const CHARS:String = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
      private static var lookup:Object = null;

      public static function encode(src:ByteArray) : String
      {
         var out:Array = [];
         var i:uint = 0;
         var n:uint = src.length;
         while(i < n)
         {
            var b0:uint = src[i++];
            var b1:int = i < n ? src[i] : -1; i++;
            var b2:int = i < n ? src[i] : -1; i++;
            out.push(CHARS.charAt(b0 >> 2));
            out.push(CHARS.charAt(((b0 & 3) << 4) | (b1 < 0 ? 0 : b1 >> 4)));
            out.push(b1 < 0 ? "=" : CHARS.charAt(((b1 & 15) << 2) | (b2 < 0 ? 0 : b2 >> 6)));
            out.push(b2 < 0 ? "=" : CHARS.charAt(b2 & 63));
         }
         return out.join("");
      }

      public static function decode(s:String) : ByteArray
      {
         if(lookup == null)
         {
            lookup = {};
            for(var k:int = 0; k < CHARS.length; k++) lookup[CHARS.charAt(k)] = k;
         }
         var out:ByteArray = new ByteArray();
         var buf:uint = 0;
         var bits:int = 0;
         for(var i:int = 0; i < s.length; i++)
         {
            var c:String = s.charAt(i);
            if(c == "=") break;
            var v:* = lookup[c];
            if(v === undefined) continue;
            buf = ((buf << 6) | v) & 0xFFFFFF;
            bits += 6;
            if(bits >= 8)
            {
               bits -= 8;
               out.writeByte((buf >> bits) & 0xFF);
            }
         }
         out.position = 0;
         return out;
      }
   }
}
